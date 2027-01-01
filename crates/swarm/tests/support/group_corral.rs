// Group-local names repeat. Key every file by the full corral name.
use std::{env, fs, fs::OpenOptions, io::Write, process::exit, thread, time::Duration};

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    env::set_current_dir(env::var_os("CORRAL_HOME").unwrap()).unwrap();
    let name = &args[1];
    let key = name.replace('/', "_");
    let file = format!("{key}.instance");
    let mut instance = fs::read_to_string(&file).unwrap_or_default();
    match args[0].as_str() {
        "start" => {
            fs::write(format!("{key}.start"), format!("{args:?}")).unwrap();
            if !instance.is_empty()
                || name.ends_with(&fs::read_to_string("reject").unwrap_or_else(|_| "!".into()))
            {
                exit(1);
            }
            if !name.contains("/top/") && fs::exists("slow").unwrap() {
                thread::sleep(Duration::from_millis(800));
            }
            instance = format!("i-{key}");
            fs::write(&file, &instance).unwrap();
        }
        _ if instance.is_empty() => exit(2),
        "status" => {}
        "send" => {
            writeln!(
                OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(format!("{key}.sent"))
                    .unwrap(),
                "{args:?}"
            )
            .unwrap();
            fs::write(format!("{key}.call"), "").unwrap();
        }
        "stop" => fs::remove_file(file).unwrap(),
        _ => panic!("{args:?}"),
    }
    println!(r#"{{"ok":true,"instance":"{instance}","state":"idle"}}"#);
}
