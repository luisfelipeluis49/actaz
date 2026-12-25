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
    console: &mut Console,
) -> laravel::Result<()> {
    let request = FirmRequest {
        name: &name,
        slug: &slug,
        domain: &domain,
        admin_name: &admin_name,
        admin_email: &admin_email,
    };
    let delivery = if print_invite_link {
        InviteDelivery::Caller
    } else {
        InviteDelivery::Email
    };
    let created = create_firm(&request, delivery).await?;
    report(console, &created, print_invite_link);
    Ok(())
}

fn report(console: &mut Console, created: &CreatedFirm, print_invite_link: bool) {
    console.success(format!("Escritório {} criado.", created.firm.name));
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
