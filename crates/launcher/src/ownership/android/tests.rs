use super::*;

const TRIAL: &str = "com.mojang.minecrafttrialpe";
const OTHER_SIGNER: [u8; 32] = [7; 32];
const TEST_SIGNER: [u8; 32] = [3; 32];

/// A device's installed packages and signer metadata.
#[derive(Clone)]
struct Device {
    sdk: u32,
    packages: Vec<(&'static str, Vec<[u8; 32]>)>,
    unreadable: Vec<Option<&'static str>>,
}

impl Device {
    fn with_game(sdk: u32) -> Self {
        Self {
            sdk,
            packages: vec![(PACKAGE, vec![TEST_SIGNER])],
            unreadable: Vec::new(),
        }
    }

    fn signers(&self, package: &str) -> Result<Option<&Vec<[u8; 32]>>, ReadFailed> {
        if self.unreadable.contains(&Some(package)) {
            return Err(ReadFailed);
        }
        Ok(self
            .packages
            .iter()
            .find(|(name, _)| *name == package)
            .map(|(_, signers)| signers))
    }

    fn signed(mut self, package: &'static str, signers: Vec<[u8; 32]>) -> Self {
        self.packages.retain(|(name, _)| *name != package);
        self.packages.push((package, signers));
        self
    }

    fn without(mut self, package: &str) -> Self {
        self.packages.retain(|(name, _)| *name != package);
        self
    }

    fn probe(mut self) -> Probe {
        probe(&mut self)
    }

    fn check(self) -> Install {
        self.probe().install
    }
}

impl Packages for Device {
    fn sdk(&mut self) -> Result<u32, ReadFailed> {
        if self.unreadable.contains(&None) {
            return Err(ReadFailed);
        }
        Ok(self.sdk)
    }

    fn installed(&mut self, package: &str) -> Result<bool, ReadFailed> {
        Ok(self.signers(package)?.is_some())
    }
}

const API_LEVELS: [u32; 6] = [26, 27, 28, 29, 30, 35];

/// Official Minecraft passes on every supported Android API without any Play Store metadata.
#[test]
fn official_game_is_accepted_without_google_play_or_install_source_checks() {
    for sdk in API_LEVELS {
        let probe = Device::with_game(sdk).probe();
        assert_eq!(probe.install, Install::Verified, "API {sdk}");
        let local = probe.local();
        assert!(local.store_usable, "API {sdk}");
        assert_eq!(local.install, LocalInstall::Found, "API {sdk}");
        assert_eq!(local.store_app, None, "API {sdk}");
    }
}

#[test]
fn only_the_full_game_package_counts() {
    for sdk in API_LEVELS {
        let none = Device::with_game(sdk).without(PACKAGE);
        assert_eq!(none.clone().check(), Install::Missing, "API {sdk}");
        let trial = none.signed(TRIAL, vec![TEST_SIGNER]);
        assert_eq!(trial.check(), Install::Missing, "trial on API {sdk}");
    }
}

/// Repackaged and modified APKs with different signing certificates are accepted.
#[test]
fn modified_signer_is_accepted() {
    for signers in [vec![], vec![TEST_SIGNER, OTHER_SIGNER]] {
        let device = Device::with_game(27).signed(PACKAGE, signers);
        assert_eq!(device.check(), Install::Verified);
    }
}

#[test]
fn a_different_signer_still_counts_as_installed_minecraft() {
    for sdk in API_LEVELS {
        let device = Device::with_game(sdk).signed(PACKAGE, vec![OTHER_SIGNER]);
        assert_eq!(device.check(), Install::Verified, "API {sdk}");
    }
}

#[test]
fn unreadable_package_metadata_fails_closed() {
    let device = Device {
        unreadable: vec![Some(PACKAGE)],
        ..Device::with_game(35)
    };
    let probe = device.probe();
    assert_eq!(probe.install, Install::Unreadable);
    assert_eq!(probe.local().install, LocalInstall::Unreadable);
}

#[test]
fn the_manifest_only_needs_visibility_of_the_game_package() {
    let source = include_str!("../../../../../packaging/android/AndroidManifest.xml");
    let manifest: String = source
        .split("<!--")
        .enumerate()
        .map(|(index, part)| {
            if index == 0 {
                part
            } else {
                part.split_once("-->").map_or("", |(_, rest)| rest)
            }
        })
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ");
    let queries = manifest
        .split_once("<queries>")
        .and_then(|(_, rest)| rest.split_once("</queries>"))
        .map_or("", |(queries, _)| queries);
    let game_query = format!("<package android:name=\"{PACKAGE}\"");
    assert!(
        queries.contains(&game_query),
        "Minecraft is not under <queries>"
    );
    assert!(
        !queries.contains("com.android.vending"),
        "Play Store must not be required"
    );
    assert!(!manifest.contains("QUERY_ALL_PACKAGES"));
}
