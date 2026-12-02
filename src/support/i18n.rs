use laravel::time::civil;

pub fn format_date_br(date: civil::Date) -> String {
    format!("{:02}/{:02}/{:04}", date.day(), date.month(), date.year())
}

pub fn msg_unauthorized_pt_br() -> &'static str {
    "Você não tem permissão para realizar esta ação."
}

pub fn msg_profile_updated_pt_br() -> &'static str {
    "Perfil de acesso atualizado com sucesso."
}

pub fn msg_invalid_credentials_pt_br() -> &'static str {
    "E-mail ou senha inválidos."
}
