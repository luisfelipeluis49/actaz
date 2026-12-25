use crate::support::local_time::TIMEZONE;

/// Tells the owner of the account that somebody else switched the second factor off.
pub struct TwoFactorResetMail<'a> {
    pub name: &'a str,
    /// Who did it, as the person knows them.
    /// With its preposition: "por Ana Prado", "pelo responsável …".
    pub by: &'a str,
}

impl TwoFactorResetMail<'_> {
    pub fn subject(&self) -> String {
        "Sua verificação em duas etapas foi desativada — ActaZ".to_owned()
    }

    pub fn text_body(&self) -> laravel::Result<String> {
        let when = laravel::now().in_tz(TIMEZONE)?.strftime("%d/%m/%Y às %H:%M");
        Ok(format!(
            "Olá, {name}.\n\n\
             A verificação em duas etapas da sua conta no ActaZ foi desativada em {when} (horário de Brasília) {by}. \
             Todos os seus dispositivos foram desconectados.\n\n\
             A sua senha continua a mesma. Entre de novo e ative a verificação outra vez em Segurança.\n\n\
             Se você não pediu isto, avise o seu escritório e troque a sua senha agora.",
            name = self.name,
            by = self.by,
        ))
    }
}
