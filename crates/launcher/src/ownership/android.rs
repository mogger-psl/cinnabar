//! Android's local Minecraft check: the full Minecraft package must be installed.
//! Installer and signer are deliberately irrelevant, allowing compatible repackaged APKs.

use super::{LocalInstall, LocalProbe};

/// The full game; the trial package never counts.
pub const PACKAGE: &str = "com.mojang.minecraftpe";

/// Play's web listing, which a browser can open even when Play isn't installed.
pub const STORE_LISTING: &str =
    "https://play.google.com/store/apps/details?id=com.mojang.minecraftpe";

/// A `PackageManager` read that failed for any reason but the package being absent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReadFailed;

/// `PackageManager` reads about the Minecraft package, one platform call each.
pub trait Packages {
    /// `Build.VERSION.SDK_INT`.
    fn sdk(&mut self) -> Result<u32, ReadFailed>;
    /// Whether `package` is installed for this user, enabled or not; absent is `Ok(false)`.
    fn installed(&mut self, package: &str) -> Result<bool, ReadFailed>;
}

/// Result of checking the full Minecraft package.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Install {
    Verified,
    Missing,
    /// A read failed before the check could finish.
    Unreadable,
}

impl Install {
    /// A short code for the log.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Missing => "missing",
            Self::Unreadable => "unreadable",
        }
    }
}

/// One look at whether the full Minecraft package is installed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Probe {
    pub install: Install,
}

impl Probe {
    /// The platform-neutral view used by the ownership gate. Android's local package check is
    /// available without Google Play; the Play app is not needed to inspect installed packages.
    #[must_use]
    pub const fn local(self) -> LocalProbe {
        LocalProbe {
            store_usable: true,
            install: match self.install {
                Install::Verified => LocalInstall::Found,
                Install::Unreadable => LocalInstall::Unreadable,
                Install::Missing => LocalInstall::NotFound,
            },
            store_app: None,
        }
    }
}

/// Checks only whether the full Minecraft package is installed. It does not inspect the APK
/// signer or installer, and does not require Google Play to be installed, enabled or genuine.
pub fn probe(packages: &mut impl Packages) -> Probe {
    Probe {
        install: check(packages).unwrap_or(Install::Unreadable),
    }
}

fn check(packages: &mut impl Packages) -> Result<Install, ReadFailed> {
    if packages.installed(PACKAGE)? {
        Ok(Install::Verified)
    } else {
        Ok(Install::Missing)
    }
}

#[cfg(test)]
mod tests;
