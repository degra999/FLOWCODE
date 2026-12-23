fn main() {
    println!("cargo:rerun-if-env-changed=FLOWCODE_TASK_COUNTER_UI_FILE");
    let ui_file = std::env::var("FLOWCODE_TASK_COUNTER_UI_FILE")
        .unwrap_or_else(|_| "../task_counter/ui/app.slint".to_string());
    slint_build::compile(&ui_file).expect("failed to compile task-counter Slint UI");
}
