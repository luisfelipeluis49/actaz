use crate::support::local_time::TIMEZONE;

/// The link that sets a new password. It goes out through the mail outbox.
pub struct PasswordResetLinkMail<'a> {
    pub name: &'a str,
    pub url: &'a str,
    pub minutes: i64,
}

impl PasswordResetLinkMail<'_> {
    pub fn subject(&self) -> String {
        "Redefinição de senha — ActaZ".to_owned()
    }

    pub fn text_body(&self) -> String {
        format!(
            "Olá, {name}.\n\n\
             Recebemos um pedido para redefinir a sua senha no ActaZ. Abra o link abaixo para escolher uma nova senha:\n\n\
             {url}\n\n\
             O link vale por {minutes} minutos e pode ser usado uma vez. Um novo pedido cancela este link.\n\n\
             Se você não fez este pedido, ignore esta mensagem: a sua senha continua a mesma. Não encaminhe este e-mail.",
            name = self.name,
            url = self.url,
            minutes = self.minutes,
        )
    }
}

/// Tells the owner of the account that a link set a new password.
pub struct PasswordChangedMail<'a> {
    pub name: &'a str,
}

impl PasswordChangedMail<'_> {
    pub fn subject(&self) -> String {
        "Sua senha foi alterada — ActaZ".to_owned()
    }

    pub fn text_body(&self) -> laravel::Result<String> {
        let when = laravel::now().in_tz(TIMEZONE)?.strftime("%d/%m/%Y às %H:%M");
        Ok(format!(
            "Olá, {name}.\n\n\
             A sua senha no ActaZ foi alterada em {when} (horário de Brasília), pelo link de redefinição enviado a este \
             e-mail. Todos os dispositivos foram desconectados.\n\n\
             Se não foi você, peça agora um novo link em \"Esqueci minha senha\", na página de acesso, e avise o \
             administrador do seu escritório.",
            name = self.name,
        ))
    }
}
