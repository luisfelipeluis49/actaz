use laravel::console::{Console, command};

use crate::services::two_factor_reset::reset_by_operator;

/// Switch off the two-step login of a person who lost the phone and the recovery codes.
///
/// For a firm whose only administrator is locked out. Otherwise another administrator does it under "Usuários & Perfis".
/// First make sure, by a call to a number you already know, that the request comes from the person: an e-mail is not
/// enough. The password stays as it is, every session ends, and the person gets an e-mail about it.
#[command("user:reset-2fa")]
pub async fn reset(
    /// E-mail that the person signs in with.
    #[arg(long)]
    email: String,
    /// Why, and how you checked who asked. It stays in the activity log of the firm.
    #[arg(long)]
    reason: String,
    console: &mut Console,
) -> laravel::Result<()> {
    reset_by_operator(&email, &reason).await?;
    console.success("Verificação em duas etapas desativada. A pessoa entra só com a senha e deve ativá-la de novo.");
    Ok(())
}
