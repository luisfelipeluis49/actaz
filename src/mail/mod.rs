pub mod invite_member;
pub mod outbox;
pub mod password_recovery;
pub mod portal;
pub mod two_factor_reset;

pub use invite_member::MemberInviteMail;
pub use outbox::OutboxPlainMail;
pub use password_recovery::{PasswordChangedMail, PasswordResetLinkMail};
pub use portal::{PortalDocumentRequestMail, PortalInvitationMail, PortalLoginCodeMail, PortalNewsMail};
pub use two_factor_reset::TwoFactorResetMail;
