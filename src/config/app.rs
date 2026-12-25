use laravel::config::app::App;
use laravel::config::{self, Env};

/// Every screen is in Brazilian Portuguese, so the framework's own messages are too (#519): their translations are in
/// `lang/pt_BR.json`. Not an environment setting: no deployment speaks another language.
#[config::section]
fn app(env: &Env) -> App {
    App {
        locale: "pt_BR".into(),
        ..App::from_env(env)
    }
}
