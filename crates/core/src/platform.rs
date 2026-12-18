use serde::{Deserialize, Serialize};
use std::fmt;

#[cfg(windows)]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Os {
    Windows,
    Macos,
    Linux,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Arch {
    X86_64,
    Aarch64,
    X86,
    Arm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Platform {
    pub os: Os,
    pub arch: Arch,
}

impl Os {
    pub const ALL: [Os; 3] = [Os::Windows, Os::Macos, Os::Linux];

    pub fn current() -> Option<Os> {
        match std::env::consts::OS {
            "windows" => Some(Os::Windows),
            "macos" => Some(Os::Macos),
            "linux" => Some(Os::Linux),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Os::Windows => "windows",
            Os::Macos => "macos",
            Os::Linux => "linux",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Os::Windows => "Windows",
            Os::Macos => "macOS",
            Os::Linux => "Linux",
        }
    }
}

impl Arch {
    pub fn current() -> Option<Arch> {
        match std::env::consts::ARCH {
            "x86_64" => Some(Arch::X86_64),
            "aarch64" => Some(Arch::Aarch64),
            "x86" => Some(Arch::X86),
            "arm" => Some(Arch::Arm),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Arch::X86_64 => "x86_64",
            Arch::Aarch64 => "aarch64",
            Arch::X86 => "x86",
            Arch::Arm => "arm",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Arch::X86_64 => "x86-64",
            Arch::Aarch64 => "ARM64",
            Arch::X86 => "x86",
            Arch::Arm => "ARM",
        }
    }
}

impl Platform {
    /// The platform this binary was built for. Rustyard ships native builds
    /// for each supported target, so this is also the platform it runs on.
    pub fn current() -> Option<Platform> {
        Some(Platform {
            os: Os::current()?,
            arch: Arch::current()?,
        })
    }

    /// Platforms the registry tool evaluates every application against.
    pub const TARGETS: [Platform; 6] = [
        Platform {
            os: Os::Windows,
            arch: Arch::X86_64,
        },
        Platform {
            os: Os::Windows,
            arch: Arch::Aarch64,
        },
        Platform {
            os: Os::Macos,
            arch: Arch::X86_64,
        },
        Platform {
            os: Os::Macos,
            arch: Arch::Aarch64,
        },
        Platform {
            os: Os::Linux,
            arch: Arch::X86_64,
        },
        Platform {
            os: Os::Linux,
            arch: Arch::Aarch64,
        },
    ];

    /// Architectures this platform can run, best first. ARM64 Windows and
    /// macOS run x86-64 binaries through the OS's own emulation layer.
    pub fn runnable_arches(self) -> &'static [Arch] {
        match (self.os, self.arch) {
            (Os::Windows, Arch::Aarch64) => &[Arch::Aarch64, Arch::X86_64],
            (Os::Macos, Arch::Aarch64) => &[Arch::Aarch64, Arch::X86_64],
            (Os::Windows, Arch::X86_64) => &[Arch::X86_64, Arch::X86],
            (_, Arch::X86_64) => &[Arch::X86_64],
            (_, Arch::Aarch64) => &[Arch::Aarch64],
            (_, Arch::X86) => &[Arch::X86],
            (_, Arch::Arm) => &[Arch::Arm],
        }
    }

    /// `linux-x86_64`: names the platform in files and CI job names.
    pub fn key(self) -> String {
        format!("{}-{}", self.os.key(), self.arch.key())
    }

    /// One of [`Platform::TARGETS`] by its [`key`](Platform::key).
    pub fn from_key(key: &str) -> Option<Platform> {
        Platform::TARGETS.into_iter().find(|p| p.key() == key)
    }

    pub fn exe_suffix(self) -> &'static str {
        if self.os == Os::Windows { ".exe" } else { "" }
    }
}

impl fmt::Display for Platform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.os.label(), self.arch.label())
    }
}
