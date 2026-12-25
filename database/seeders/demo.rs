//! The demo firm for a developer's machine and for the automated tests. Never for a server: the password is public.

use laravel::db::query;
use laravel::model::{create, update};

use crate::models::firm::{DEMO_FIRM_SLUG, PublicOabRegistration, PublicSiteIdentity};
use crate::models::{FaqItem, Firm, FirmUser, Profile, PublicSiteContent, User};
use crate::services::demo_account_check::{DEMO_ACCOUNTS, DEMO_PASSWORD};
use crate::services::firm_setup;

/// Needs the access profiles of the reference data.
pub(super) async fn seed() -> laravel::Result<()> {
    let firm = seed_firm().await?;
    firm_setup::add_missing_defaults(firm.id).await?;
    firm_setup::add_first_stagnation_rule(firm.id).await?;
    seed_users(&firm).await?;
    seed_nfse_settings(&firm).await
}

async fn profile_id(name: &str) -> laravel::Result<i64> {
    let profile = Profile::query().filter(Profile::name.eq(name)).first_or_fail().await?;
    Ok(profile.id)
}

async fn seed_nfse_settings(firm: &Firm) -> laravel::Result<()> {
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
    if let Some(mut existing) = Firm::query().filter(Firm::slug.eq(DEMO_FIRM_SLUG)).first().await? {
        // A demo firm from before the content moved out of the code (#495) keeps its designed website, also when somebody
        // has saved other content in the meantime.
        let seeded = super::demo_website::content();
        let content = match existing.public_site_content.clone() {
            None => Some(seeded),
            Some(saved) if saved.demo.is_none() => Some(PublicSiteContent {
                demo: seeded.demo,
                ..saved
            }),
            Some(_) => None,
        };
        if content.is_some() {
            update!(existing {
                public_site_content: content
            })
            .await?;
        }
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

    let identity = PublicSiteIdentity {
        responsible_name: Some("Escritório de Demonstração".to_owned()),
        registrations: vec![PublicOabRegistration {
            number: "9999999".to_owned(),
            state: "SP".to_owned(),
        }],
        revocation_email: Some("privacidade@example.test".to_owned()),
        revocation_phone: None,
        ..Default::default()
    };

    create!(Firm {
        name: "Gammaro & Gonçalves Advogados",
        slug: DEMO_FIRM_SLUG,
        oab_registration: Some("OAB/SP (placeholder — confirmar com sócios)".to_string()),
        address: Some("São Paulo, SP (placeholder — confirmar com Figma)".to_string()),
        phone: Some("+55 11 0000-0000".to_string()),
        whatsapp_number: Some("5511900000000".to_string()),
        faq_items: serde_json::to_value(&faqs).unwrap_or_default(),
        public_site_identity: Some(identity),
        website_enabled: true,
        public_site_content: Some(super::demo_website::content()),
    })
    .await
}

async fn seed_users(firm: &Firm) -> laravel::Result<()> {
    for account in DEMO_ACCOUNTS {
        let (name, email) = (account.name, account.email);
        let profile_id = profile_id(account.profile).await?;
        let user = if let Some(existing) = User::query().filter(User::email.eq(email)).first().await? {
            existing
        } else {
            create!(User::factory() {
                name: name,
                email: email,
                password: DEMO_PASSWORD,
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
                supervision_kind: (account.profile == "SupervisedLawyer").then_some("estagiario"),
            })
            .await?;
        }
    }

    let firm_id = firm.id;
    let supervisor_profile = profile_id("AutonomousLawyer").await?;
    let assistant_profile = profile_id("SupervisedLawyer").await?;
    let (supervisor_email, assistant_email) = (DEMO_ACCOUNTS[1].email, DEMO_ACCOUNTS[2].email);
    let supervisor_id = query!(
        "SELECT member.id FROM firm_user AS member JOIN users ON users.id = member.user_id
        WHERE member.firm_id = {firm_id} AND member.profile_id = {supervisor_profile}
            AND member.active AND users.email = {supervisor_email}"
    )
    .scalar::<i64>()
    .await?;
    if let Some(supervisor_id) = supervisor_id {
        let assistant_id = query!(
            "UPDATE firm_user AS member SET supervision_kind = 'estagiario',
            supervisor_membership_id = {supervisor_id} FROM users
            WHERE member.firm_id = {firm_id} AND member.profile_id = {assistant_profile} AND member.active
                AND member.supervisor_membership_id IS NULL
                AND users.id = member.user_id AND users.email = {assistant_email}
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
