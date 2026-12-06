use laravel::mail::{Mailable, Message};

#[derive(Clone)]
pub struct MemberInviteMail {
    pub firm_name: String,
    pub invitee_name: String,
    pub accept_url: String,
    pub ttl_days: i64,
}

impl Mailable for MemberInviteMail {
    fn build(&self) -> laravel::Result<Message> {
        let body = format!(
            "Olá, {name}.\n\n\
             Você foi convidado para integrar a equipe do escritório {firm} no ActaZ.\n\n\
             Acesse o link abaixo para aceitar o convite e definir sua senha:\n\
             {url}\n\n\
             Este convite expira em {ttl_days} dias.\n\
             Se você não esperava este convite, ignore esta mensagem.",
            name = self.invitee_name,
            firm = self.firm_name,
            url = self.accept_url,
            ttl_days = self.ttl_days,
        );
        Ok(Message::new()
            .subject(format!("Convite para a equipe — {}", self.firm_name))
            .text(body))
    }
}
