// A separate file per synthetic agent. Tests drive status and send results.
use std::{
    env,
    fs::{self, OpenOptions},
    io::Write,
    process::exit,
    time::SystemTime,
};

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    let name = &args[1];
    let id = name.rsplit('/').next().unwrap();
    env::set_current_dir(env::var_os("CORRAL_HOME").unwrap()).unwrap();
    let read = |suffix: &str| fs::read_to_string(format!("{id}.{suffix}")).unwrap_or_default();
    let log = |suffix: &str| {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(format!("{id}.{suffix}"))
            .unwrap()
            .write_all(format!("{args:?}\n").as_bytes())
            .unwrap();
    };
    let mut instance = read("instance");
    let mut state = read("state");
    if state.is_empty() {
        state = "working".into();
    }
    match args[0].as_str() {
        "start" => {
            log("start");
            if !read("reject").is_empty() || !instance.is_empty() {
                exit(1);
            }
            instance = format!("i-{id}");
            fs::write(format!("{id}.instance"), &instance).unwrap();
        }
        "status" if id == "main" => log("status"),
        "status" => {}
        "send" => {
            let refusal = read("refuse").parse::<i32>();
            log("attempt");
            if let Ok(code) = refusal {
                println!(r#"{{"ok":false,"error":"not_idle"}}"#);
                exit(code);
            }
            fs::write(format!("{id}.state"), "working").unwrap();
            log("sent");
            if !read("unknown").is_empty() {
                exit(3);
            }
            let unconfirmed = read("unconfirmed");
            let confirmed = unconfirmed.is_empty() || !args[2].contains(&unconfirmed);
            println!(r#"{{"ok":true,"instance":"{instance}","confirmed":{confirmed}}}"#);
            return;
        }
        "stop" => {
            log("stop");
            if !read("reject").is_empty() {
                exit(1);
            }
            fs::remove_file(format!("{id}.instance")).unwrap();
        }
        _ => panic!("{args:?}"),
    }
    if instance.is_empty() {
        exit(2);
    }
    let sandbox = if read("wall").is_empty() {
        "null"
    } else {
        r#"{"profile":"dev"}"#
    };
    let failure = read("failure");
    let failure = if failure.is_empty() { "null" } else { &failure };
    let paused = !read("paused").is_empty();
    let steer = !read("steer").is_empty();
    let input = match read("input_age").parse::<f64>() {
        Ok(age) => {
            let now = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_secs_f64();
            (now - age).to_string()
        }
        Err(_) => "null".into(),
    };
    println!(
        r#"{{"ok":true,"name":"{name}","instance":"{instance}","state":"{state}","child_sandbox":{sandbox},"failure":{failure},"paused":{paused},"last_human_input":{input},"supports":{{"steer":{steer}}}}}"#
    );
}
