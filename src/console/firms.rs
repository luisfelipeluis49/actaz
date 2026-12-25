use laravel::console::{Console, command};

use crate::services::firm_setup::{CreatedFirm, FirmRequest, InviteDelivery, create_firm};
use crate::services::user_lifecycle::INVITE_TTL_DAYS;

/// Create a law firm and invite its first administrator.
///
/// The administrator gets the normal invitation by e-mail and chooses the password through its link. This command never
/// shows or stores a password. When anything fails, nothing is created.
#[command("firm:create")]
pub async fn create(
    /// Name of the firm, as its members and clients see it.
    #[arg(long)]
    name: String,
    /// Short unique name in lowercase, such as `silva-souza`.
    #[arg(long)]
    slug: String,
    /// Host name of the firm's website and ERP, such as `silvasouza.com.br`, without `https://`.
    #[arg(long)]
    domain: String,
    /// Name of the first administrator.
    #[arg(long)]
    admin_name: String,
    /// E-mail of the first administrator.
    #[arg(long)]
    admin_email: String,
    /// Print the invitation link instead of sending it, for a server that cannot send e-mail yet. The link is SECRET:
    /// whoever opens it first becomes administrator. Do not run this where the output is recorded.
    #[arg(long)]
    print_invite_link: bool,
    /// Put the public website online at once. Without it the domain shows only the login page and the client portal.
    #[arg(long)]
    publish_website: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let request = FirmRequest {
        name: &name,
        slug: &slug,
        domain: &domain,
        admin_name: &admin_name,
        admin_email: &admin_email,
        website_enabled: publish_website,
    };
    let created = create_firm(&request, delivery(print_invite_link)).await?;
    report(console, &created, print_invite_link);
    Ok(())
}

fn delivery(print_invite_link: bool) -> InviteDelivery {
    if print_invite_link {
        InviteDelivery::Caller
    } else {
        InviteDelivery::Email
    }
}

fn report(console: &mut Console, created: &CreatedFirm, print_invite_link: bool) {
    console.success(format!("Escritório {} criado.", created.firm.name));
    console.info(if created.firm.website_enabled {
        "Site público ligado. Confira os textos no domínio do escritório."
    } else {
        "Site público desligado. O administrador liga em Administração > Identificação pública do site."
    });
    if print_invite_link {
        console.warn(format!(
            "Link secreto, válido por {INVITE_TTL_DAYS} dias. Entregue-o só ao administrador:"
        ));
        console.line(&created.invite.accept_url);
    } else {
        console.info(format!(
            "Convite enviado por e-mail ao administrador, válido por {INVITE_TTL_DAYS} dias."
        ));
    }
}
