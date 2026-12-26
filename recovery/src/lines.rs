//! What Recovery can do: the lines of its list, what each says of itself, and why one
//! cannot be used now.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::boot::{self, Info, NextStart};
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::lang::{t, tf, tr};
use duffos_sdk::packages::{self, Installed};
use duffos_sdk::fs;

/// The report of the last time the system broke down, if it ever has.
pub const FAILURE: &str = "/System/Logs/failure.txt";

/// A thing that can be done, in the order of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    GoBack,
    Check,
    Settings,
    Programs,
    Start,
    Failure,
    Prompt,
}

impl Line {
    pub const ALL: [Self; 7] =
        [Self::GoBack, Self::Check, Self::Settings, Self::Programs, Self::Start, Self::Failure, Self::Prompt];

    pub fn icon(self) -> Icon {
        match self {
            Line::GoBack => Icon::History,
            Line::Check => Icon::Disk,
            Line::Settings => Icon::Gear,
            Line::Programs => Icon::Package,
            Line::Start => Icon::Power,
            Line::Failure => Icon::Notepad,
            Line::Prompt => Icon::Terminal,
        }
    }
}

/// What there is to know about this system before one of the lines can be used.
#[derive(PartialEq, Eq)]
pub struct Known {
    /// `None` if the system does not say.
    pub info: Option<Info>,
    /// The programs that were installed from packages.
    pub programs: Vec<Installed>,
    has_failed: bool,
    is_settled: bool,
    has_gone_back: bool,
    in_record: Option<String>,
}

impl Known {
    /// `is_settled`: this start has run for so long that the system has said by now whether
    /// there is a version before. `has_gone_back`: this program has had the next start take
    /// that one, which the system does not say. `in_record`: the version before that stands
    /// in the boot record since this program has repaired it. The system reads that once.
    pub fn look(is_settled: bool, has_gone_back: bool, in_record: Option<String>) -> Self {
        Self {
            info: boot::info().ok(),
            programs: packages::installed(),
            has_failed: fs::exists(FAILURE),
            is_settled,
            has_gone_back,
            in_record,
        }
    }

    fn is_live(&self) -> bool {
        self.info.as_ref().is_some_and(|info| info.live)
    }

    /// The version one can go back to.
    pub fn before(&self) -> Option<&str> {
        self.info.as_ref().and_then(|info| info.before.as_deref()).or(self.in_record.as_deref())
    }

    /// Whether the next start was asked to check the disk.
    pub fn is_check_asked(&self) -> bool {
        self.info.as_ref().is_some_and(|info| info.next == Some(NextStart::Check))
    }

    /// Why a line cannot be used now, in English; `None` if it can.
    pub fn refusal(&self, line: Line) -> Option<&'static str> {
        let has_manager = self.info.as_ref().is_some_and(|info| info.manager);
        match line {
            Line::GoBack if self.before().is_some() => None,
            Line::GoBack if self.is_live() => Some(t!("DuffOS runs from a medium, which has one version.")),
            Line::Start if self.is_live() => Some(t!("DuffOS runs from a medium. Install DuffOS repairs one on a disk.")),
            Line::GoBack | Line::Start if !has_manager => Some(t!("That is for a DuffOS that was installed on a disk.")),
            Line::GoBack if !self.is_settled => Some(t!("Whether there is one is known a few seconds after the start.")),
            Line::GoBack => Some(t!("The boot record names no version before this one.")),
            Line::Start => {
                let is_there = self.info.as_ref().is_some_and(|info| info.partition.is_some() && info.root.is_some());
                (!is_there).then_some(t!("The disk the computer was started from is not there."))
            }
            Line::Check if self.is_live() => Some(t!("DuffOS runs from memory. No disk is in use that could be checked.")),
            Line::Check => {
                let is_offered = self.info.as_ref().is_some_and(|info| info.offers.contains(&NextStart::Check));
                (!is_offered).then_some(t!("Nobody here can tell the next start to do that."))
            }
            Line::Programs => self.programs.is_empty().then_some(t!("No program was installed from a package.")),
            Line::Failure => (!self.has_failed).then_some(t!("There is no report of one.")),
            Line::Settings | Line::Prompt => None,
        }
    }

    pub fn title(&self, line: Line) -> String {
        match (line, self.before()) {
            (Line::GoBack, Some(before)) => tf!("Go back to DuffOS {version}", version = before),
            (line, _) => String::from(tr(match line {
                Line::GoBack => t!("Go back to the version before"),
                Line::Check => t!("Check the disk"),
                Line::Settings => t!("Put the settings back"),
                Line::Programs => t!("Take a program off"),
                Line::Start => t!("Repair the start"),
                Line::Failure => t!("Look at the last failure"),
                Line::Prompt => t!("Command Prompt"),
            })),
        }
    }

    /// The line below the title: what it does, or why it cannot be used.
    pub fn about(&self, line: Line) -> &'static str {
        if let Some(why) = self.refusal(line) {
            return tr(why);
        }
        tr(match line {
            Line::GoBack if self.has_gone_back => t!("The next start does it. This version stays on the disk."),
            Line::GoBack => t!("If this version makes trouble. It stays on the disk."),
            Line::Check if self.is_check_asked() => t!("The next start does it, and says what it has found."),
            Line::Check => t!("At the next start, which says what it has found."),
            Line::Settings => t!("As on a new computer. The old ones are kept in a folder."),
            Line::Programs => t!("One that was installed from a package and makes trouble."),
            Line::Start => t!("If the computer does not find DuffOS, or only an older one."),
            Line::Failure => t!("What the system wrote down when it broke down."),
            Line::Prompt => t!("For whoever knows the commands."),
        })
    }
}
