//! Android's local-install probe: `PackageManager` reads for the decision in
//! [`launcher::ownership::android`].

use std::sync::OnceLock;

use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JObject},
};
use launcher::ownership::{
    LocalProbe,
    android::{self as policy, Packages, ReadFailed},
};
/// `PackageManager.MATCH_DISABLED_UNTIL_USED_COMPONENTS`, so a package disabled until used still
/// reads as installed.
const MATCH_DISABLED_UNTIL_USED: i32 = 0x8000;
/// Local references one probe creates, with room to spare.
const LOCAL_FRAME: i32 = 32;

/// The application context, for processes whose activity is not the `NativeActivity`.
static CONTEXT: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();

/// Lets [`probe`] run where `ndk_context` is not set, such as the setup activity; later calls
/// keep the first context.
pub fn use_context(env: &mut JNIEnv<'_>, context: &JObject<'_>) -> jni::errors::Result<()> {
    if CONTEXT.get().is_some() {
        return Ok(());
    }
    let application = env
        .call_method(
            context,
            "getApplicationContext",
            "()Landroid/content/Context;",
            &[],
        )?
        .l()?;
    let global = env.new_global_ref(application)?;
    let _ = CONTEXT.set((env.get_java_vm()?, global));
    Ok(())
}

/// Checks whether the Minecraft package is installed on the calling thread, uncached.
/// Google Play and the package's installer are not queried.
pub(super) fn probe() -> LocalProbe {
    let probe = with_packages(|packages: &mut Jni<'_, '_>| policy::probe(packages)).unwrap_or_else(
        |error| {
            tracing::warn!(%error, "Minecraft package probe failed");
            policy::Probe {
                install: policy::Install::Unreadable,
            }
        },
    );
    tracing::info!(
        source = "local_install",
        result = probe.install.reason(),
        "Minecraft package probed"
    );
    probe.local()
}

/// Runs `read` over this app's `PackageManager`.
fn with_packages<T>(read: impl FnOnce(&mut Jni<'_, '_>) -> T) -> jni::errors::Result<T> {
    with_context(|env, context| {
        env.with_local_frame(LOCAL_FRAME, |env| -> jni::errors::Result<_> {
            let manager = env
                .call_method(
                    context,
                    "getPackageManager",
                    "()Landroid/content/pm/PackageManager;",
                    &[],
                )?
                .l()?;
            Ok(read(&mut Jni { env, manager }))
        })
    })
}

/// Runs `probe` with an attached environment and the application context.
pub(crate) fn with_context<T>(
    probe: impl FnOnce(&mut JNIEnv<'_>, &JObject<'_>) -> jni::errors::Result<T>,
) -> jni::errors::Result<T> {
    if let Some((vm, context)) = CONTEXT.get() {
        let mut env = vm.attach_current_thread()?;
        return clearing(&mut *env, |env| probe(env, context.as_obj()));
    }
    let context = ndk_context::android_context();
    // SAFETY: android-activity publishes the process's live VM and Application here.
    let vm = unsafe { JavaVM::from_raw(context.vm().cast())? };
    let mut env = vm.attach_current_thread()?;
    // SAFETY: As above, the Application is a live global reference.
    let application = unsafe { JObject::from_raw(context.context().cast()) };
    clearing(&mut *env, |env| probe(env, &application))
}

/// Clears any pending Java exception; true when it was `NameNotFoundException`, which means the
/// package is not installed for this user.
fn clear_absent_package(env: &mut JNIEnv<'_>) -> bool {
    let thrown = env
        .exception_occurred()
        .ok()
        .filter(|thrown| !thrown.is_null());
    let _ = env.exception_clear();
    thrown.is_some_and(|thrown| {
        env.is_instance_of(
            &thrown,
            "android/content/pm/PackageManager$NameNotFoundException",
        )
        .unwrap_or(false)
    })
}

/// Runs `call`, clearing any Java exception it left pending.
fn clearing<'local, T>(
    env: &mut JNIEnv<'local>,
    call: impl FnOnce(&mut JNIEnv<'local>) -> jni::errors::Result<T>,
) -> jni::errors::Result<T> {
    let result = call(env);
    if result.is_err() && env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    result
}

/// [`Packages`] over a live `PackageManager`.
struct Jni<'a, 'local> {
    env: &'a mut JNIEnv<'local>,
    manager: JObject<'local>,
}

impl<'local> Jni<'_, 'local> {
    /// One read; any failure or thrown exception is [`ReadFailed`].
    fn read<T>(
        &mut self,
        read: impl FnOnce(&mut JNIEnv<'local>, &JObject<'local>) -> jni::errors::Result<T>,
    ) -> Result<T, ReadFailed> {
        let Self { env, manager } = self;
        clearing(&mut **env, |env| read(env, &*manager)).map_err(|_| ReadFailed)
    }
}

impl Packages for Jni<'_, '_> {
    fn sdk(&mut self) -> Result<u32, ReadFailed> {
        let sdk = self.read(|env, _| {
            env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?
                .i()
        })?;
        u32::try_from(sdk).map_err(|_| ReadFailed)
    }

    fn installed(&mut self, package: &str) -> Result<bool, ReadFailed> {
        let Self { env, manager } = self;
        match package_info(&mut **env, &*manager, package, MATCH_DISABLED_UNTIL_USED) {
            Ok(info) => Ok(!info.is_null()),
            // Only `NameNotFoundException` means absent; anything else is a failed read.
            Err(_) if clear_absent_package(&mut **env) => Ok(false),
            Err(_) => Err(ReadFailed),
        }
    }
}

/// `getPackageInfo(package, flags)`; throws `NameNotFoundException` when not installed for this
/// user.
fn package_info<'local>(
    env: &mut JNIEnv<'local>,
    manager: &JObject<'_>,
    package: &str,
    flags: i32,
) -> jni::errors::Result<JObject<'local>> {
    let name = env.new_string(package)?;
    env.call_method(
        manager,
        "getPackageInfo",
        "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;",
        &[(&name).into(), flags.into()],
    )?
    .l()
}
