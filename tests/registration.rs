//! Everything that laravel-rust finds by an attribute is in the running application, whichever crate holds it.
//!
//! laravel-rust searches only the crate `app` by itself. A listener, command, scheduled task, config section or service
//! of another crate is ignored without a word until that crate is registered (docs/adr/0089-layers-and-crates.md), and a
//! file that no `mod` line names is not compiled at all. These tests compare the source, what the compiled crates offer
//! and what the application holds.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use app::services::domicilio::DomicilioApi;
use laravel::config::Config;
use laravel::prelude::*;
use laravel::schedule::Schedule;
use laravel::{config, console, container, event, queue, schedule};

/// The crates that hold code of `src/` and `database/`.
const CRATES: [&str; 2] = ["app", "actaz_core"];

fn rust_files(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).expect("source folder").flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

/// The attribute lines (`#[...]`) of all code that the application compiles.
fn attributes() -> Vec<String> {
    attributes_in(&["src", "crates", "database/seeders"])
}

fn attributes_in(folders: &[&str]) -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for folder in folders {
        rust_files(&root.join(folder), &mut files);
    }
    let source = files.iter().map(|file| fs::read_to_string(file).expect("source file"));
    source
        .flat_map(|text| text.lines().map(|line| line.trim().to_owned()).collect::<Vec<_>>())
        .filter(|line| line.starts_with("#["))
        .collect()
}

/// How many attributes start with one of `starts`. Zero means that this test looks for the wrong text.
fn in_source(starts: &[&str]) -> usize {
    let found = attributes()
        .iter()
        .filter(|line| starts.iter().any(|start| line.starts_with(start)))
        .count();
    assert!(found > 0, "no {starts:?} in the source");
    found
}

/// The items of one kind that come from this repository, not from laravel-rust.
fn ours<T>(items: impl IntoIterator<Item = &'static T>, crate_name: fn(&T) -> &'static str) -> Vec<&'static T> {
    items
        .into_iter()
        .filter(|item| CRATES.contains(&crate_name(item)))
        .collect()
}

/// What `read` returns while the application is put together, after everything was registered.
fn during_setup(
    hook: impl FnOnce(
        laravel::foundation::ApplicationBuilder,
        Arc<Mutex<String>>,
    ) -> laravel::foundation::ApplicationBuilder,
) -> String {
    let seen = Arc::new(Mutex::new(String::new()));
    let _app = hook(app::testing::configure(), Arc::clone(&seen)).create();
    let text = seen.lock().expect("not poisoned").clone();
    assert!(!text.is_empty(), "the hook did not run");
    text
}

#[test]
fn every_job_can_run_from_the_queue() {
    let registered: BTreeSet<String> = laravel::__inventory::iter::<queue::__Registration>
        .into_iter()
        .filter_map(|job| format!("{job:?}").split('"').nth(1).map(str::to_owned))
        .collect();
    assert!(in_source(&["#[job("]) >= 35);
    for line in attributes().iter().filter(|line| line.starts_with("#[job(")) {
        let name = line.split('"').nth(1).expect("the name is the first text of `#[job]`");
        assert!(registered.contains(name), "job `{name}` is not registered");
    }
}

#[test]
fn every_listener_is_registered() {
    let listeners = ours(laravel::__inventory::iter::<event::__Registration>, |listener| {
        listener.crate_name
    });
    assert_eq!(listeners.len(), in_source(&["#[listener]", "#[listener("]));
    // `Dispatcher` shows the crates it searched, not its listeners.
    let dispatcher = during_setup(|builder, seen| {
        builder.with_events(move |events, _| *seen.lock().expect("not poisoned") = format!("{events:?}"))
    });
    for listener in listeners {
        let crate_name = format!("{:?}", listener.crate_name);
        assert!(
            dispatcher.contains(&crate_name),
            "`{}` is ignored: {dispatcher}",
            (listener.name)()
        );
    }
}

#[test]
fn every_command_is_registered() {
    let commands = ours(laravel::__inventory::iter::<console::__Registration>, |command| {
        command.crate_name
    });
    assert_eq!(commands.len(), in_source(&["#[command(\"", "#[command(name"]));
    let registered = during_setup(|builder, seen| {
        builder.with_commands(move |commands, _| *seen.lock().expect("not poisoned") = format!("{commands:?}"))
    });
    for command in commands {
        let name = format!("{:?}", (command.definition)().get_name());
        assert!(registered.contains(&name), "command {name} is not registered");
    }
}

#[test]
fn every_scheduled_task_is_registered() {
    let functions = ours(laravel::__inventory::iter::<schedule::__Registration>, |tasks| {
        tasks.crate_name
    });
    assert_eq!(functions.len(), in_source(&["#[schedule::tasks]"]));
    let registered = during_setup(|builder, seen| {
        builder.with_schedule(move |schedule, _| *seen.lock().expect("not poisoned") = format!("{schedule:?}"))
    });
    let app = app::testing::create();
    for tasks in functions {
        let mut own = Schedule::default();
        (tasks.define)(&mut own, app.config());
        let own = format!("{own:?}");
        let own = own.trim_matches(['[', ']']);
        assert!(!own.is_empty(), "`{}` schedules nothing", (tasks.name)());
        assert!(
            registered.contains(own),
            "`{}` is ignored: {registered}",
            (tasks.name)()
        );
    }
}

/// The settings as sorted lines: the application's own sections have no fixed order.
fn lines(config: &Config) -> Vec<String> {
    let mut lines: Vec<String> = format!("{config:#?}").lines().map(str::to_owned).collect();
    lines.sort_unstable();
    lines
}

/// Setting a section again changes nothing when the application already has it.
fn changed_by(section: &config::__Registration, config: &Config, env: &config::Env) -> bool {
    let mut again = config.clone();
    (section.configure)(&mut again, env);
    lines(&again) != lines(config)
}

#[test]
fn every_config_section_is_registered() {
    let sections = ours(laravel::__inventory::iter::<config::__Registration>, |section| {
        section.crate_name
    });
    assert_eq!(sections.len(), in_source(&["#[config::section]"]) + derived_sections());
    let _app = app::testing::configure()
        // With an address in the environment, laravel-rust alone sets up the same connection as `config/database.rs`.
        .with_env("DATABASE_URL", "")
        .with_config(move |config, env| {
            let bare = Config::from_env(env);
            for section in sections {
                let name = (section.name)();
                assert!(
                    changed_by(section, &bare, env),
                    "this test cannot see whether `{name}` is set"
                );
                assert!(
                    !changed_by(section, config, env),
                    "config section `{name}` is not registered"
                );
            }
        })
        .create();
}

fn derived_sections() -> usize {
    attributes()
        .iter()
        .filter(|line| line.starts_with("#[derive(") && line.contains("Section"))
        .count()
}

#[laravel::test]
async fn every_service_is_registered(app: Application) {
    let services = ours(laravel::__inventory::iter::<container::__Registration>, |service| {
        service.crate_name
    });
    // The one service with an attribute; add a line here for the next one.
    assert_eq!(services.len(), in_source(&["#[singleton", "#[scoped", "#[transient"]));
    assert_eq!(services.len(), 1);
    let _ = app.resolve::<dyn DomicilioApi>().await;
}

#[test]
fn both_crates_are_the_ones_searched() {
    let names: BTreeSet<&str> = laravel::__inventory::iter::<config::__Registration>
        .into_iter()
        .map(|section| section.crate_name)
        .chain(
            laravel::__inventory::iter::<event::__Registration>
                .into_iter()
                .map(|item| item.crate_name),
        )
        .chain(
            laravel::__inventory::iter::<console::__Registration>
                .into_iter()
                .map(|item| item.crate_name),
        )
        .chain(
            laravel::__inventory::iter::<schedule::__Registration>
                .into_iter()
                .map(|item| item.crate_name),
        )
        .chain(
            laravel::__inventory::iter::<container::__Registration>
                .into_iter()
                .map(|item| item.crate_name),
        )
        .filter(|name| !name.starts_with("laravel"))
        .collect();
    assert_eq!(
        names,
        BTreeSet::from(CRATES),
        "register the new crate and add it to CRATES"
    );
}

/// `CoreServiceProvider` does not register these two kinds, so laravel-rust would ignore them in the core crate.
#[test]
fn seeders_and_auth_pages_stay_in_app() {
    let core = [
        "src/config",
        "src/events",
        "src/mail",
        "src/models",
        "src/services",
        "src/support",
    ];
    let ignored: Vec<String> = attributes_in(&core)
        .into_iter()
        .filter(|line| line.contains("seeder") || line.contains("auth_page"))
        .collect();
    assert!(
        ignored.is_empty(),
        "move these to `app`, or register them for the core crate: {ignored:?}"
    );
}
