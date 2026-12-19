use laravel::mail::{Mailable, Message};

#[derive(Clone)]
pub struct OutboxPlainMail {
    pub subject: String,
    pub body: String,
}

impl Mailable for OutboxPlainMail {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject(self.subject.clone()).text(self.body.clone()))
    }
}
