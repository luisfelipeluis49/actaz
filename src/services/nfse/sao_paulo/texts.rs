//! Wording of the shared document states for São Paulo.

use crate::services::nfse::contract::{ProviderTexts, StateText};
use crate::services::nfse::provider::NfseEnvironment;

pub(super) const TEXTS: ProviderTexts = ProviderTexts {
    duplicate_document: "A prefeitura informou que este RPS já existe. Consulte o resultado para recuperar a nota.",
    missing_issue_date: StateText {
        message: "A prefeitura emitiu a NFS-e, mas a data de emissão está ausente ou ilegível. A fatura ainda não recebeu o número da nota.",
        guidance: "Confira a data no portal da prefeitura. Um administrador pode informar essa data na fatura.",
    },
    missing_issue_date_on_repair: "A NFS-e está salva, mas a data de emissão está ausente ou ilegível. Um administrador pode informar a data conferida no portal da prefeitura.",
    identity_conflict_guidance: "Confira no portal da prefeitura qual nota usou este RPS. Um administrador pode encerrar esta tentativa e escolher uma série de RPS que só o ActaZ use.",
    conflict_closed_guidance: "Tentativa encerrada por conflito. Antes de emitir de novo, escolha nas configurações de NFS-e uma série de RPS que só o ActaZ use.",
    stored_note_is_ours: "A nota da prefeitura corresponde a esta fatura (RPS, prestador, cliente, valor e data). O conflito não foi encerrado e a nota ficou como autorizada.",
    cancellation_not_found: StateText {
        message: "A nota ainda consta como válida na prefeitura. Isso não prova que o cancelamento falhou.",
        guidance: "Aguarde alguns minutos e consulte de novo, ou confira a nota no portal da prefeitura.",
    },
    resend_after_change_refused: "Não é possível reenviar o mesmo RPS depois de mudar o emissor, o ambiente ou o CNPJ do escritório.",
};

pub(super) const fn not_found(environment: NfseEnvironment) -> StateText {
    match environment {
        NfseEnvironment::Homologacao => StateText {
            message: "O teste da prefeitura de São Paulo só valida o envio e não guarda nada, então não há o que consultar.",
            guidance: "Envie o mesmo RPS de novo para repetir a validação.",
        },
        NfseEnvironment::Producao => StateText {
            message: "A prefeitura não localizou nota para este RPS. O envio anterior ainda pode estar em processamento.",
            guidance: "Você pode reenviar o mesmo RPS sem alterações. Antes de enviar, o ActaZ consulta a prefeitura de novo e recupera a nota se ela já existir.",
        },
    }
}
