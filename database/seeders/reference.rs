//! Data that ActaZ needs in every environment: access profiles, permissions and the court calendar, plus the defaults
//! that later versions added for the firms that already exist. No firm and no user is created here.

use laravel::model::create;

use super::court_calendar;
use crate::models::{Firm, Permission, Profile, ProfilePermission};
use crate::services::firm_setup;

pub(super) async fn seed() -> laravel::Result<()> {
    let profiles = seed_profiles().await?;
    let permissions = seed_permissions().await?;
    seed_profile_permissions(&profiles, &permissions).await?;
    // Court calendar reference data (#25)
    court_calendar::seed().await?;
    for firm in Firm::query().get().await? {
        firm_setup::add_missing_defaults(firm.id).await?;
    }
    Ok(())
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
