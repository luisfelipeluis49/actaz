use laravel::mail::{Mailable, Message};

#[derive(Clone)]
pub struct PortalLoginCodeMail {
    pub firm_name: String,
    pub contact_name: String,
    pub magic_url: String,
    pub otp_code: String,
    pub ttl_minutes: i64,
}

impl Mailable for PortalLoginCodeMail {
    fn build(&self) -> laravel::Result<Message> {
        let body = format!(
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
        );
        Ok(Message::new()
            .subject(format!("Acesso ao Portal do Cliente — {}", self.firm_name))
            .text(body))
    }
}

#[derive(Clone)]
pub struct PortalDocumentRequestMail {
    pub firm_name: String,
    pub contact_name: String,
    pub document_label: String,
    pub portal_url: String,
}

impl Mailable for PortalDocumentRequestMail {
    fn build(&self) -> laravel::Result<Message> {
        let body = format!(
            "Olá, {contact}.\n\n\
             O escritório {firm} solicitou o envio do seguinte documento no Portal do Cliente:\n\
             - {label}\n\n\
             Acesse o portal para enviar o arquivo: {url}",
            contact = self.contact_name,
            firm = self.firm_name,
            label = self.document_label,
            url = self.portal_url,
        );
        Ok(Message::new()
            .subject(format!("Solicitação de documento — {}", self.firm_name))
            .text(body))
    }
}
