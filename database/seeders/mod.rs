pub mod court_calendar;
mod intake_checklists;

use laravel::db::{query, seeder};
use laravel::model::create;

use crate::models::firm::{PublicOabRegistration, PublicSiteIdentity};
use crate::models::{FaqItem, Firm, FirmUser, Permission, Profile, ProfilePermission, StagnationRule, User};

#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    let firm = seed_firm().await?;
    query!("SELECT seed_finance_categories(id) FROM firms")
        .statement()
        .await?;
    query!("INSERT INTO finance_categories(firm_id,code,name,nature) SELECT id,'tarifas_bancarias','Tarifas bancárias','despesa' FROM firms ON CONFLICT(firm_id,code) DO NOTHING")
        .statement()
        .await?;
    let profiles = seed_profiles().await?;
    let permissions = seed_permissions().await?;
    seed_profile_permissions(&profiles, &permissions).await?;
    seed_demo_users(&firm, &profiles).await?;
    // Court calendar reference data (#25)
    court_calendar::seed().await?;
    // Stagnation alerts (#31)
    seed_stagnation_rule(&firm).await?;
    intake_checklists::seed().await?;
    seed_demo_nfse_settings(&firm).await?;

    Ok(())
}

async fn seed_demo_nfse_settings(firm: &Firm) -> laravel::Result<()> {
    if !matches!(laravel::config().app.env.as_str(), "local" | "testing") {
        return Ok(());
    }
    query!(
        "INSERT INTO firm_nfse_settings (
            firm_id, enabled, environment, cnpj, municipality_ibge, municipality_convenio,
            op_simp_nac, reg_ap_trib_sn, reg_esp_trib, national_service_code, dps_series,
            created_at, updated_at
         ) VALUES (
            {firm.id}, FALSE, 'homologacao', '11222333000181', '3550308', 'emissor_proprio',
            '3', '1', '0', '171401', '00001', NOW(), NOW()
         )
         ON CONFLICT (firm_id) DO NOTHING"
    )
    .statement()
    .await?;
    Ok(())
}

async fn seed_firm() -> laravel::Result<Firm> {
    if let Some(existing) = Firm::query().filter(Firm::slug.eq("gammaro-goncalves")).first().await? {
        return Ok(existing);
    }

    let faqs = vec![
        FaqItem {
            question: "Como acompanhar meu processo?".to_string(),
            answer: "Clientes cadastrados podem acompanhar andamentos e prazos pelo Portal do Cliente ou pelo WhatsApp oficial do escritório.".to_string(),
        },
        FaqItem {
            question: "Quais áreas o escritório atende?".to_string(),
            answer: "Atuamos em Direito Empresarial, do Trabalho, Tributário, Societário, Recuperação Judicial e Falência, do Consumidor, Imobiliário e Administrativo.".to_string(),
        },
    ];

    let environment = &laravel::config().app.env;
    let demo_identity = (matches!(environment.as_str(), "local" | "testing")).then(|| PublicSiteIdentity {
        responsible_name: Some("Escritório de Demonstração".to_owned()),
        registrations: vec![PublicOabRegistration {
            number: "9999999".to_owned(),
            state: "SP".to_owned(),
        }],
        revocation_email: Some("privacidade@example.test".to_owned()),
        revocation_phone: None,
        ..Default::default()
    });

    create!(Firm {
        name: "Gammaro & Gonçalves Advogados",
        slug: "gammaro-goncalves",
        oab_registration: Some("OAB/SP (placeholder — confirmar com sócios)".to_string()),
        address: Some("São Paulo, SP (placeholder — confirmar com Figma)".to_string()),
        phone: Some("+55 11 0000-0000".to_string()),
        whatsapp_number: Some("5511900000000".to_string()),
        faq_items: serde_json::to_value(&faqs).unwrap_or_default(),
        public_site_identity: demo_identity,
    })
    .await
}

async fn seed_profiles() -> laravel::Result<Vec<Profile>> {
    let defs = [
        (
            "Administrator",
            "Administrador",
            "Acesso total de gestão, permissões e financeiro do escritório.",
        ),
        (
            "AutonomousLawyer",
            "Advogado Autônomo",
            "Gestão completa de processos, prazos, documentos e clientes próprios.",
        ),
        (
            "SupervisedLawyer",
            "Advogado Supervisionado",
            "Atuação em processos e prazos sob revisão de advogado supervisor.",
        ),
        (
            "Collaborator",
            "Colaborador",
            "Apoio operacional em agenda, tarefas e triagem inicial.",
        ),
    ];

    let mut result = Vec::with_capacity(defs.len());
    for (name, label_pt, description) in defs {
        if let Some(existing) = Profile::query().filter(Profile::name.eq(name)).first().await? {
            result.push(existing);
        } else {
            result.push(
                create!(Profile {
                    name,
                    label_pt,
                    description,
                })
                .await?,
            );
        }
    }
    Ok(result)
}

async fn seed_permissions() -> laravel::Result<Vec<Permission>> {
    let defs = [
        ("crm.contacts.view", "crm", "Visualizar leads e clientes"),
        ("crm.contacts.manage", "crm", "Criar e editar leads e clientes"),
        ("crm.funnel.manage", "crm", "Gerenciar funil de atendimento e propostas"),
        ("law.cases.view", "law", "Visualizar processos e prazos"),
        ("law.cases.manage", "law", "Criar e editar processos e prazos"),
        ("law.documents.manage", "law", "Gerenciar contratos e GED"),
        (
            "vencimentos.gerir",
            "law",
            "Gerenciar vencimentos e obrigações de documentos e contratos",
        ),
        (
            "assinaturas.gerir",
            "law",
            "Enviar documentos do Cofre para assinatura eletrônica",
        ),
        (
            "monitoramento.gerir",
            "law",
            "Ligar e desligar o monitoramento de andamentos dos processos e acompanhar falhas",
        ),
        ("relatorios.ver", "adm", "Consultar relatórios gerenciais"),
        (
            "impostos.ver",
            "adm",
            "Ver a apuração mensal estimada de impostos do escritório",
        ),
        (
            "impostos.gerir",
            "adm",
            "Gerenciar o perfil tributário e conferir a apuração mensal de impostos",
        ),
        ("law.vault.view", "law", "Visualizar documentos do Cofre"),
        ("law.vault.manage", "law", "Adicionar e remover documentos do Cofre"),
        (
            "documentos.gerir_ciclo",
            "law",
            "Gerenciar ciclo de vida, versões e retenção de documentos do Cofre",
        ),
        (
            "documentos.descartar",
            "law",
            "Solicitar e aprovar eliminação de documentos e configurar prazos de retenção",
        ),
        ("documentos.validar", "law", "Validar documentos exigidos de clientes"),
        (
            "modelos.gerir",
            "law",
            "Criar, editar e publicar modelos de documentos e cláusulas",
        ),
        ("modelos.usar", "law", "Gerar minutas a partir de modelos publicados"),
        (
            "calculadoras.usar",
            "law",
            "Usar calculadoras jurídicas (correção, verbas rescisórias, honorários, parcelas)",
        ),
        (
            "jurimetria.ver",
            "law",
            "Consultar a jurimetria do escritório (distribuição de desfechos e taxa de êxito)",
        ),
        ("agentes.usar", "law", "Usar o Assistente de IA no ERP"),
        (
            "agentes.auditar",
            "law",
            "Auditar sessões e execuções dos agentes de IA",
        ),
        ("conectores.usar", "law", "Usar conectores externos (Microsoft 365)"),
        ("law.billing.manage", "law", "Gerenciar honorários e faturamento"),
        ("timesheet.log", "law", "Lançar horas em processos que pode visualizar"),
        ("timesheet.approve", "law", "Aprovar horas registradas"),
        ("adm.finances.manage", "adm", "Gerenciar contas a pagar e receber"),
        ("finance.view", "finance", "Visualizar contas e lançamentos financeiros"),
        (
            "finance.manage",
            "finance",
            "Gerenciar contas e lançamentos financeiros",
        ),
        ("expense.log", "law", "Registrar despesas em processos visíveis"),
        ("adm.users.manage", "adm", "Gerenciar usuários e perfis de acesso"),
        (
            "equipe.gerir",
            "adm",
            "Gerenciar ciclo de vida da equipe, convites, suspensões, SoD e revisão de acessos",
        ),
        ("adm.reports.view", "adm", "Visualizar relatórios gerenciais"),
        ("agenda.view", "shared", "Visualizar agenda e quadro de tarefas"),
        ("agenda.manage", "shared", "Criar e editar compromissos e tarefas"),
        // Court calendar (#25)
        ("law.calendar.view", "law", "Visualizar o calendário forense"),
        (
            "law.calendar.manage",
            "law",
            "Cadastrar, revisar e revogar entradas do calendário forense",
        ),
        // Sealed cases and court credentials (#28)
        (
            "law.cases.sealed.manage",
            "law",
            "Marcar processos em segredo de justiça e gerenciar quem pode acessá-los",
        ),
        // Firm owners and administrators see every case, strict secrecy included (ADR 0017)
        (
            "law.cases.all.view",
            "law",
            "Ver todos os processos do escritório, inclusive os em sigilo estrito (acessos registrados)",
        ),
        (
            "law.credentials.view",
            "law",
            "Ver e revelar credenciais de portais dos tribunais",
        ),
        (
            "law.credentials.manage",
            "law",
            "Cadastrar e editar credenciais de portais dos tribunais",
        ),
        // Publications (#27)
        (
            "law.publications.view",
            "law",
            "Visualizar publicações e intimações capturadas",
        ),
        (
            "law.publications.manage",
            "law",
            "Triar publicações: vincular a processos, descartar e gerar prazos",
        ),
        // Deadline workflow (#29)
        (
            "law.deadlines.double_check",
            "law",
            "Conferir protocolos de prazos (dupla checagem) e marcá-los como cumpridos",
        ),
        // Stagnation alerts (#31)
        (
            "law.stagnation.manage",
            "law",
            "Configurar os prazos de alerta de processos parados",
        ),
        // Publication operations (#89)
        (
            "law.publications.audit",
            "law",
            "Ver a auditoria da reconciliação dos cadernos do DJEN",
        ),
        // LGPD erasure requests on case data (#105)
        (
            "law.erasure_requests.manage",
            "law",
            "Registrar e responder pedidos de eliminação de dados (LGPD) de processos",
        ),
        // Domicílio Judicial Eletrônico for client companies (#82)
        (
            "law.domicilio.view",
            "law",
            "Ver as comunicações do Domicílio Judicial Eletrônico das empresas clientes",
        ),
        (
            "law.domicilio.manage",
            "law",
            "Configurar o Domicílio das empresas clientes: autorizações, representantes, credenciais e monitoramento",
        ),
        (
            "law.domicilio.open",
            "law",
            "Abrir o teor de comunicações do Domicílio (registra ciência em nome da empresa cliente)",
        ),
        // RAG & Firm memory (#56)
        (
            "law.memory.view",
            "law",
            "Visualizar a memória do escritório e propostas de agentes",
        ),
        (
            "law.memory.manage",
            "law",
            "Adicionar, editar, aprovar e remover entradas da memória do escritório",
        ),
        // Client portal (#62)
        (
            "portal.gerir",
            "crm",
            "Gerenciar acesso e visibilidade do Portal do Cliente",
        ),
        // WhatsApp AI assistant (#61)
        (
            "whatsapp.gerir",
            "crm",
            "Visualizar atendimentos e enviar respostas manuais no WhatsApp",
        ),
        // LGPD data-subject requests (#76)
        (
            "lgpd.gerir",
            "adm",
            "Gerenciar solicitações de titulares de dados (LGPD)",
        ),
        // Confidentiality & LGPD controls (#74)
        (
            "confidencial.ver_todos",
            "law",
            "Visualizar processos e documentos confidenciais de qualquer equipe do escritório",
        ),
        (
            "exportar.dados",
            "adm",
            "Exportar dados em massa (CSV/JSON) de contatos, finanças e auditorias",
        ),
    ];

    let mut result = Vec::with_capacity(defs.len());
    for (key, area, description) in defs {
        if let Some(existing) = Permission::query().filter(Permission::key.eq(key)).first().await? {
            result.push(existing);
        } else {
            result.push(create!(Permission { key, area, description }).await?);
        }
    }
    Ok(result)
}

async fn seed_profile_permissions(profiles: &[Profile], permissions: &[Permission]) -> laravel::Result<()> {
    let admin = &profiles[0];
    let autonomous = &profiles[1];
    let supervised = &profiles[2];
    let collaborator = &profiles[3];

    let grant = |profile_id: i64, keys: &[&str]| {
        let perm_ids: Vec<i64> = permissions
            .iter()
            .filter(|p| keys.contains(&p.key.as_str()))
            .map(|p| p.id)
            .collect();
        async move {
            for permission_id in perm_ids {
                let exists = ProfilePermission::query()
                    .filter(
                        ProfilePermission::profile_id.eq(profile_id)
                            & ProfilePermission::permission_id.eq(permission_id),
                    )
                    .first()
                    .await?;
                if exists.is_none() {
                    create!(ProfilePermission {
                        profile_id,
                        permission_id,
                    })
                    .await?;
                }
            }
            Ok::<_, laravel::Error>(())
        }
    };

    let all_keys: Vec<&str> = permissions.iter().map(|p| p.key.as_str()).collect();
    grant(admin.id, &all_keys).await?;
    grant(
        autonomous.id,
        &[
            "crm.contacts.view",
            "crm.contacts.manage",
            "crm.funnel.manage",
            "law.cases.view",
            "law.cases.manage",
            "law.documents.manage",
            "vencimentos.gerir",
            "assinaturas.gerir",
            "monitoramento.gerir",
            "law.vault.view",
            "law.vault.manage",
            "modelos.gerir",
            "modelos.usar",
            "calculadoras.usar",
            "jurimetria.ver",
            "law.billing.manage",
            "expense.log",
            "timesheet.log",
            "agenda.view",
            "agenda.manage",
            "law.calendar.view",
            // #28
            "law.credentials.view",
            "law.credentials.manage",
            "law.publications.view",
            "law.publications.manage",
            // #29
            "law.deadlines.double_check",
            // #82
            "law.domicilio.view",
            "law.domicilio.manage",
            "law.domicilio.open",
            // #56
            "law.memory.view",
            "law.memory.manage",
        ],
    )
    .await?;
    grant(
        supervised.id,
        &[
            "crm.contacts.view",
            "law.cases.view",
            "timesheet.log",
            "law.cases.manage",
            "expense.log",
            "law.documents.manage",
            "law.vault.view",
            "law.vault.manage",
            "modelos.usar",
            "calculadoras.usar",
            "jurimetria.ver",
            "agenda.view",
            "agenda.manage",
            "law.calendar.view",
            // #28
            "law.credentials.view",
            "law.publications.view",
            "law.publications.manage",
            // #82: sees the communications; opening them registers ciência, so it stays with autonomous lawyers
            "law.domicilio.view",
            // #56
            "law.memory.view",
            "law.memory.manage",
        ],
    )
    .await?;
    grant(
        collaborator.id,
        &[
            "crm.contacts.view",
            "crm.contacts.manage",
            "law.cases.view",
            "law.vault.view",
            "expense.log",
            "timesheet.log",
            "agenda.view",
            "agenda.manage",
            "law.publications.view",
            "law.memory.view",
        ],
    )
    .await?;

    Ok(())
}

/// Stagnation alerts (#31): a 60-day firm default for the demo firm. Firms without a rule get no alerts.
async fn seed_stagnation_rule(firm: &Firm) -> laravel::Result<()> {
    let exists = StagnationRule::query()
        .filter(StagnationRule::firm_id.eq(firm.id) & StagnationRule::practice_area.is_null())
        .exists()
        .await?;
    if !exists {
        create!(StagnationRule {
            firm_id: firm.id,
            practice_area: None::<String>,
            days: 60,
        })
        .await?;
    }
    Ok(())
}

async fn seed_demo_users(firm: &Firm, profiles: &[Profile]) -> laravel::Result<()> {
    let users = [
        ("Administrador Demo", "admin@gammarogoncalves.com.br", profiles[0].id),
        (
            "Advogado Autônomo Demo",
            "autonomo@gammarogoncalves.com.br",
            profiles[1].id,
        ),
        (
            "Advogado Supervisionado Demo",
            "supervisionado@gammarogoncalves.com.br",
            profiles[2].id,
        ),
        (
            "Colaborador Demo",
            "colaborador@gammarogoncalves.com.br",
            profiles[3].id,
        ),
    ];

    for (name, email, profile_id) in users {
        let user = if let Some(existing) = User::query().filter(User::email.eq(email)).first().await? {
            existing
        } else {
            create!(User::factory() {
                name: name,
                email: email,
            })
            .await?
        };

        let membership = FirmUser::query()
            .filter(FirmUser::firm_id.eq(firm.id) & FirmUser::user_id.eq(user.id))
            .first()
            .await?;

        if membership.is_none() {
            create!(FirmUser {
                firm_id: firm.id,
                user_id: user.id,
                profile_id,
                active: true,
                supervision_kind: (profile_id == profiles[2].id).then_some("estagiario"),
            })
            .await?;
        }
    }

    let firm_id = firm.id;
    let supervisor_profile = profiles[1].id;
    let assistant_profile = profiles[2].id;
    let supervisor_id = query!(
        "SELECT member.id FROM firm_user AS member JOIN users ON users.id = member.user_id
        WHERE member.firm_id = {firm_id} AND member.profile_id = {supervisor_profile}
            AND member.active AND users.email = 'autonomo@gammarogoncalves.com.br'"
    )
    .scalar::<i64>()
    .await?;
    if let Some(supervisor_id) = supervisor_id {
        let assistant_id = query!(
            "UPDATE firm_user AS member SET supervision_kind = 'estagiario',
            supervisor_membership_id = {supervisor_id} FROM users
            WHERE member.firm_id = {firm_id} AND member.profile_id = {assistant_profile} AND member.active
                AND member.supervisor_membership_id IS NULL
                AND users.id = member.user_id AND users.email = 'supervisionado@gammarogoncalves.com.br'
            RETURNING member.id"
        )
        .scalar::<i64>()
        .await?;
        // Default tests create their own CRM records. The interactive demo gets a dedicated sample.
        if let Some(assistant_id) =
            assistant_id.filter(|_| laravel::config().app.env != laravel::config::app::Environment::Testing)
        {
            seed_supervision_opportunity(firm_id, supervisor_id, assistant_id).await?;
        }
    }

    Ok(())
}

/// Seeds one assisted opportunity. Idempotent: an existing opportunity for the demo contact is left alone.
pub async fn seed_supervision_opportunity(firm_id: i64, supervisor_id: i64, assistant_id: i64) -> laravel::Result<()> {
    laravel::db::transaction(async |tx| {
        crate::services::crm_funnel::lock_funnel(tx, firm_id).await?;
        let contact_id = query!("SELECT id FROM contacts WHERE firm_id = {firm_id}
            AND email = 'triagem-demo@example.test' ORDER BY id LIMIT 1").scalar::<i64>().await?;
        let contact_id = if let Some(id) = contact_id {
            id
        } else {
            let id = query!("INSERT INTO contacts (firm_id, name, email, contact_type, status, source, created_at, updated_at)
                VALUES ({firm_id}, 'Contato de demonstração', 'triagem-demo@example.test', 'lead', 'active',
                    'manual', now(), now()) RETURNING id").scalar::<i64>().await?.ok_or_else(|| laravel::abort(500))?;
            crate::services::contact_match_keys::recompute_for_contact(tx, firm_id, id).await?;
            id
        };
        query!("INSERT INTO opportunities (firm_id, contact_id, stage_id, title, responsible_member_id, assistant_membership_id)
            SELECT {firm_id}, {contact_id}, stage.id, 'Triagem supervisionada', {supervisor_id}, {assistant_id}
            FROM funnel_stages AS stage WHERE stage.firm_id = {firm_id} AND stage.kind = 'open'
                AND NOT EXISTS (SELECT 1 FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact_id})
            ORDER BY stage.position LIMIT 1").statement().await?;
        Ok(())
    }).await
}
