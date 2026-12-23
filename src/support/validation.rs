use laravel::validation::InvalidInput;

/// The error of one form field, for a rule the field attributes cannot state.
pub fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field.to_string(), message.to_string());
    errors.into()
}
