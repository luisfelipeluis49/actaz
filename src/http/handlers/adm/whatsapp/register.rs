//! "Registrar número": sends the PIN that a person typed to Meta, once (ADR 0057).

use laravel::hash::Password;

use super::*;
use crate::services::whatsapp::meta::{CheckFailure, Pin, RegisterRefusal, Wait, WaitUnit};
use crate::services::whatsapp::registration::{self, Outcome};

const PIN_FORMAT: &str = "O PIN tem 6 dígitos, só números.";
const REGISTERED: &str = "A Meta registrou o número. Guarde o PIN: ninguém consegue lê-lo depois.";
const ALREADY_REGISTERED: &str = "Este número já está registrado. O PIN digitado agora não foi enviado à Meta.";
const BUSY: &str = "Um pedido de registro já está em andamento. Espere um minuto e recarregue a página.";
const TOKEN_UNREADABLE: &str = "O token guardado está ilegível e não pode ser usado. Cole o token do usuário do sistema \
                                de novo, salve e registre outra vez. O PIN não foi enviado.";
const CHANGED: &str = "Os dados da conexão mudaram. Recarregue a página e tente de novo. O PIN não foi enviado.";

#[laravel::input]
#[serde(deny_unknown_fields)]
pub struct RegisterNumberInput {
    /// `Password` stays out of debug output and of the old input of the form.
    pin: Option<Password>,
    expected_revision: Option<i64>,
}

impl ValidatesRequest for RegisterNumberInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules.field("pin", [Rule::required().message(PIN_FORMAT)]))
    }
}

pub async fn register(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    whatsapp_config: Section<WhatsappConfig>,
    whatsapp_transport: Inject<dyn WhatsappTransport>,
    override_transport: Inject<WhatsappTransportOverride>,
    Valid(form): Valid<RegisterNumberInput>,
) -> laravel::Result<Redirect> {
    authorized_firm(&user, firm_id).await?;
    let pin = form.pin.as_ref().and_then(|pin| Pin::parse(pin.as_str()));
    let pin = pin.ok_or_else(|| crm_funnel::field_error("pin", PIN_FORMAT))?;
    if !whatsapp_config.is_meta_provider() {
        return Err(crm_funnel::field_error("pin", CHANGED));
    }
    let transport: &dyn WhatsappTransport = override_transport.0.as_deref().unwrap_or_else(|| &*whatsapp_transport);
    let request = registration::Request {
        firm_id,
        user_id: user.id,
        expected_revision: form.expected_revision,
        pin: &pin,
    };
    let outcome = registration::register_number(&request, transport, &whatsapp_config.graph_base_url).await?;
    if outcome == (Outcome::Registered { connected: true }) {
        // Messages that arrived while the connection was not up are still queued.
        ProcessWhatsappWebhook { firm_id }.dispatch().await?;
    }
    answer(outcome)
}

fn answer(outcome: Outcome) -> laravel::Result<Redirect> {
    let refused = |message: &str| Err(crm_funnel::field_error("pin", message));
    match outcome {
        Outcome::Registered { .. } => Ok(Redirect::to(ADM_WHATSAPP_PATH).with("status", REGISTERED)),
        Outcome::AlreadyRegistered => Ok(Redirect::to(ADM_WHATSAPP_PATH).with("status", ALREADY_REGISTERED)),
        Outcome::Busy => refused(BUSY),
        Outcome::TokenUnreadable => refused(TOKEN_UNREADABLE),
        Outcome::Changed => refused(CHANGED),
        Outcome::Refused(refusal) => refused(&sentence(refusal)),
    }
}

/// What to do about each answer of Meta. Its codes and the source are in ADR 0057.
fn sentence(refusal: RegisterRefusal) -> String {
    let fixed = match refusal {
        RegisterRefusal::WrongPin => {
            "O PIN não confere. Este número já tem a confirmação em duas etapas: use o PIN que já existe. Se ninguém se lembra dele, troque-o no WhatsApp Manager (número > Configurações > Confirmação em duas etapas) e registre com o novo."
        }
        RegisterRefusal::WrongPinOrRestricted => {
            "A Meta recusou por um de dois motivos, sem dizer qual: o PIN não é o que já existe neste número, ou a conta do WhatsApp foi restringida. Confira o PIN. Se estiver certo, veja a situação da conta no WhatsApp Manager."
        }
        RegisterRefusal::PinBlocked(wait) => return pin_blocked(wait),
        RegisterRefusal::TooManyRequests => {
            "A Meta aceita 10 pedidos de registro por número em 72 horas, e o limite foi atingido. Espere 72 horas antes de tentar de novo."
        }
        RegisterRefusal::NumberNotVerified => {
            "O número ainda não foi confirmado na Meta. No WhatsApp Manager (business.facebook.com), abra Ferramentas da conta > Telefones, escolha o número e confirme-o com o código recebido por SMS ou ligação. Depois registre aqui."
        }
        RegisterRefusal::RecentlyDeleted => {
            "Este número foi excluído há pouco na Meta, e a exclusão ainda não terminou. Espere 5 minutos e tente de novo."
        }
        RegisterRefusal::DeregistrationFailed => {
            "Um cancelamento anterior do registro deste número falhou na Meta e precisa ser refeito antes. O ActaZ não faz essa chamada: peça a quem cuida da instalação."
        }
        RegisterRefusal::Unconfirmed => {
            "A Meta não confirmou o registro, e ele pode ter sido feito. Guarde este PIN e tente de novo com o mesmo daqui a alguns minutos."
        }
        RegisterRefusal::Other(failure) => other(failure),
    };
    fixed.to_string()
}

fn other(failure: CheckFailure) -> &'static str {
    match failure {
        CheckFailure::TokenInvalid => {
            "A Meta recusou o token: ele está errado, venceu ou foi revogado. Salve um token novo no formulário abaixo e registre de novo."
        }
        CheckFailure::NoAccess => {
            "O token não tem o direito de registrar o número. Gere um token novo com as permissões whatsapp_business_messaging e whatsapp_business_management, salve-o no formulário abaixo e registre de novo."
        }
        CheckFailure::WrongId => {
            "A Meta não aceitou o Phone number ID deste pedido. Confira o ID no formulário abaixo e registre de novo."
        }
        CheckFailure::AccountRestricted => {
            "A Meta restringiu ou desativou esta conta do WhatsApp. Veja o motivo no WhatsApp Manager."
        }
        CheckFailure::RateLimited => {
            "A Meta limitou a quantidade de chamadas. Espere alguns minutos e tente de novo com o mesmo PIN."
        }
        CheckFailure::Network => {
            "Não foi possível falar com a Meta, e o PIN não chegou até ela. Tente de novo daqui a alguns minutos."
        }
        _ => {
            "A Meta recusou o registro por um motivo que o ActaZ não reconhece. Veja a situação do número no WhatsApp Manager."
        }
    }
}

fn pin_blocked(wait: Option<Wait>) -> String {
    let how_long = match wait {
        Some(wait) => format!("Espere {}", waiting_time(wait)),
        None => "A Meta não informou por quanto tempo: espere algumas horas".to_string(),
    };
    format!(
        "A Meta bloqueou por um tempo as tentativas de PIN deste número. {how_long} antes de tentar de novo, e use o PIN que já existe."
    )
}

fn waiting_time(wait: Wait) -> String {
    let (one, many) = match wait.unit {
        WaitUnit::Seconds => ("segundo", "segundos"),
        WaitUnit::Minutes => ("minuto", "minutos"),
        WaitUnit::Hours => ("hora", "horas"),
        WaitUnit::Days => ("dia", "dias"),
    };
    format!("{} {}", wait.count, if wait.count == 1 { one } else { many })
}
