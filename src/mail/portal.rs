use laravel::mail::{Mailable, Message};

#[derive(Clone)]
pub struct PortalLoginCodeMail {
    pub firm_name: String,
    pub contact_name: String,
    pub magic_url: String,
    pub otp_code: String,
    pub ttl_minutes: i64,
}

impl PortalLoginCodeMail {
    pub fn subject(&self) -> String {
        format!("Acesso ao Portal do Cliente — {}", self.firm_name)
    }

    pub fn text_body(&self) -> String {
        format!(
            "Olá, {contact}.\n\n\
             Use o link abaixo ou o código de uso único para acessar o Portal do Cliente de {firm}:\n\n\
             Link de acesso: {url}\n\
             Código de acesso: {code}\n\n\
             Este acesso expira em {ttl} minutos e pode ser usado apenas uma vez.\n\
             Se você não solicitou este acesso, ignore esta mensagem.",
            contact = self.contact_name,
            firm = self.firm_name,
            url = self.magic_url,
            code = self.otp_code,
            ttl = self.ttl_minutes,
        )
    }
}

impl Mailable for PortalLoginCodeMail {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject(self.subject()).text(self.text_body()))
    }
}

#[derive(Clone)]
pub struct PortalDocumentRequestMail {
    pub firm_name: String,
    pub contact_name: String,
    pub portal_url: String,
}

impl PortalDocumentRequestMail {
    pub fn subject(&self) -> String {
        format!("Solicitação de documento — {}", self.firm_name)
    }

    pub fn text_body(&self) -> String {
        format!(
            "Olá, {contact}.\n\n\
             O escritório {firm} pediu documentos no Portal do Cliente.\n\n\
             Entre no portal e abra o processo para ver o que foi pedido e enviar os arquivos: {url}",
            contact = self.contact_name,
            firm = self.firm_name,
            url = self.portal_url,
        )
    }
}

impl Mailable for PortalDocumentRequestMail {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject(self.subject()).text(self.text_body()))
    }
}

/// Something was released in the portal. It says neither what, nor in which case, nor to whom: anybody may read an e-mail.
#[derive(Clone)]
pub struct PortalNewsMail {
    pub firm_name: String,
    pub portal_url: String,
}

impl PortalNewsMail {
    pub fn subject(&self) -> String {
        format!("Novidade no Portal do Cliente — {}", self.firm_name)
    }

    pub fn text_body(&self) -> String {
        format!(
            "Olá.\n\n\
             O escritório {firm} colocou algo novo para você no Portal do Cliente.\n\n\
             Entre no portal para ver: {url}",
            firm = self.firm_name,
            url = self.portal_url,
        )
    }
}

impl Mailable for PortalNewsMail {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject(self.subject()).text(self.text_body()))
    }
}

/// Invites a client to the portal. It carries the address only: the client signs in with a link or code of their own.
#[derive(Clone)]
pub struct PortalInvitationMail {
    pub firm_name: String,
    pub contact_name: String,
    pub login_url: String,
    /// Documents already wait for the client; the e-mail does not say which.
    pub documents_requested: bool,
    /// Documents or invoices are already there to read; the e-mail does not say which.
    pub has_news: bool,
}

impl PortalInvitationMail {
    pub fn subject(&self) -> String {
        format!("Convite para o Portal do Cliente — {}", self.firm_name)
    }

    pub fn text_body(&self) -> String {
        let requests = if self.documents_requested {
            "O escritório já pediu documentos a você: depois de entrar, abra o processo para ver quais são e enviar.\n\n"
        } else {
            ""
        };
        let news = if self.has_news {
            "O escritório já colocou algo para você ler no portal.\n\n"
        } else {
            ""
        };
        format!(
            "Olá, {contact}.\n\n\
             O escritório {firm} convidou você para o Portal do Cliente. Nele você acompanha os seus processos e envia \
             os documentos que o escritório pedir.\n\n\
             Para entrar, abra {url} e informe este endereço de e-mail. Você receberá um link e um código de acesso; \
             não há senha.\n\n\
             {requests}{news}\
             Se você não conhece este escritório, ignore esta mensagem.",
            contact = self.contact_name,
            firm = self.firm_name,
            url = self.login_url,
        )
    }
}

impl Mailable for PortalInvitationMail {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject(self.subject()).text(self.text_body()))
    }
}
