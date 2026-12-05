//! The desktop's named navigation state machine.
//!
//! Routes carry only the current stage. Readiness is derived from the workspace
//! and the stage's own data, so a route never stores a parallel copy of it.

/// Every stage in the product workflow, plus the cross-stage Task Center.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Route {
    #[default]
    Assay,
    Metadata,
    Align,
    Annotate,
    Analysis,
    Tasks,
    Settings,
}

impl Route {
    pub(crate) const WORKFLOW: [Route; 5] = [
        Route::Assay,
        Route::Metadata,
        Route::Align,
        Route::Annotate,
        Route::Analysis,
    ];

    /// The visible order, matching the pipeline Assay → Metadata → Align →
    /// Annotate → Analysis, with Task Center last.
    pub const ALL: [Route; 7] = [
        Route::Assay,
        Route::Metadata,
        Route::Align,
        Route::Annotate,
        Route::Analysis,
        Route::Tasks,
        Route::Settings,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Route::Assay => "Assay",
            Route::Metadata => "Metadata",
            Route::Align => "Align",
            Route::Annotate => "Annotate",
            Route::Analysis => "Analysis",
            Route::Tasks => "Task Center",
            Route::Settings => "Settings",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Route::Assay => "nav-assay",
            Route::Metadata => "nav-metadata",
            Route::Align => "nav-align",
            Route::Annotate => "nav-annotate",
            Route::Analysis => "nav-analysis",
            Route::Tasks => "nav-tasks",
            Route::Settings => "nav-settings",
        }
    }

    /// The shortest honest hint about whether this stage has data to read.
    pub fn readiness(self, workspace: bool, stage: Option<&str>) -> &'static str {
        if !workspace {
            return "No workspace";
        }
        match self {
            Route::Assay => "Workspace",
            Route::Metadata => "assay.json",
            Route::Align => match stage {
                Some("source" | "assay") => "Needs a source",
                Some(_) => "Aligned data",
                None => "Reading",
            },
            Route::Annotate => match stage {
                Some("cropped" | "annotated" | "analyzed") => "ROI data",
                Some(_) => "Needs crops",
                None => "Reading",
            },
            Route::Analysis => match stage {
                Some("annotated" | "analyzed") => "Ready",
                Some(_) => "Runs on current data",
                None => "Reading",
            },
            Route::Tasks => "All tasks",
            Route::Settings => "Control & inference",
        }
    }

    /// The next stage in workflow order, if any.
    pub fn next(self) -> Option<Route> {
        let index = Self::ALL.iter().position(|route| *route == self)?;
        Self::ALL
            .get(index + 1)
            .copied()
            .filter(|route| !matches!(route, Route::Tasks | Route::Settings))
    }

    /// The previous stage in workflow order, if any.
    pub fn previous(self) -> Option<Route> {
        let index = Self::ALL.iter().position(|route| *route == self)?;
        index.checked_sub(1).map(|index| Self::ALL[index])
    }
}

/// The window's current route. Selection is a pure state transition so a test
/// can exercise it without a window.
#[derive(Debug, Default)]
pub struct Navigation {
    current: Route,
    /// Every route visited since the workspace opened, for tests and status.
    visited: Vec<Route>,
}

impl Navigation {
    pub fn select(&mut self, route: Route) -> bool {
        if self.current == route {
            return false;
        }
        self.current = route;
        if !self.visited.contains(&route) {
            self.visited.push(route);
        }
        true
    }

    pub const fn current(&self) -> Route {
        self.current
    }

    pub fn visited(&self) -> &[Route] {
        &self.visited
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_route_has_a_unique_key_and_title() {
        for (index, route) in Route::ALL.iter().enumerate() {
            assert!(!route.title().is_empty());
            let key = route.key();
            assert!(!key.is_empty());
            assert_eq!(
                Route::ALL.iter().filter(|other| other.key() == key).count(),
                1
            );
            assert_eq!(
                Route::ALL
                    .iter()
                    .filter(|other| other.title() == route.title())
                    .count(),
                1,
                "{route:?} at {index}"
            );
        }
    }

    #[test]
    fn selection_is_idempotent_and_remembers_visits() {
        let mut nav = Navigation::default();
        assert_eq!(nav.current(), Route::Assay);
        assert!(nav.select(Route::Align));
        assert!(!nav.select(Route::Align));
        assert!(nav.select(Route::Annotate));
        assert_eq!(nav.visited(), &[Route::Align, Route::Annotate]);
        assert_eq!(Route::Align.next(), Some(Route::Annotate));
        assert_eq!(Route::Annotate.previous(), Some(Route::Align));
        assert_eq!(Route::Tasks.next(), None);
    }

    #[test]
    fn readiness_reports_missing_workspace_and_stage() {
        assert_eq!(
            Route::Align.readiness(false, Some("aligned")),
            "No workspace"
        );
        assert_eq!(
            Route::Align.readiness(true, Some("assay")),
            "Needs a source"
        );
        assert_eq!(
            Route::Annotate.readiness(true, Some("assay")),
            "Needs crops"
        );
        assert_eq!(Route::Annotate.readiness(true, Some("cropped")), "ROI data");
    }
}
