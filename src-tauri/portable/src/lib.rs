//! Private native operations. No general command or arbitrary path is exposed to JS.
use serde_json::Value;
use tauri::{
    plugin::{Builder, PluginHandle, TauriPlugin},
    AppHandle, Manager, Runtime,
};

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_holo_portable);

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("holo-portable")
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            let handle =
                api.register_android_plugin("com.holobox.portable", "HoloPortablePlugin")?;
            #[cfg(target_os = "ios")]
            let handle = api.register_ios_plugin(init_plugin_holo_portable)?;
            app.manage(Portable(handle));
            Ok(())
        })
        .build()
}

struct Portable<R: Runtime>(PluginHandle<R>);

pub async fn call<R: Runtime>(
    app: &AppHandle<R>,
    command: &'static str,
    args: Value,
) -> Result<Value, String> {
    app.state::<Portable<R>>()
        .0
        .run_mobile_plugin_async(command, args)
        .await
        .map_err(|e| e.to_string())
}
