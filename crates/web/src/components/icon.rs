use yew::prelude::*;

/// Drawings of the interface, on a grid of 24 × 24 with lines in the colour of the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Check,
    Close,
    Info,
    Lock,
    More,
    Plus,
    Public,
    Reload,
    Upload,
    Users,
    Warning,
}

impl Icon {
    fn path(self) -> &'static str {
        match self {
            Self::Check => "M5 13l4 4L19 7",
            Self::Close => "M6 6l12 12M18 6L6 18",
            Self::Info => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 11v5M12 8h.01",
            Self::Lock => "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3",
            Self::More => "M5 12h.01M12 12h.01M19 12h.01",
            Self::Plus => "M12 5v14M5 12h14",
            Self::Public => "M14 4h6v6M20 4l-9 9M18 14v6H4V6h6",
            Self::Reload => "M4 8h15l-4-4M20 16H5l4 4",
            Self::Upload => "M12 16V5M7 9l5-5 5 5M4 20h16",
            Self::Users => {
                "M9 11a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM3 20c0-4 2-6 6-6s6 2 6 6M16 5a3 3 0 0 1 0 6\
                 M18 14c2 1 3 3 3 6"
            }
            Self::Warning => "M12 4l9 16H3zM12 10v4M12 17h.01",
        }
    }
}

/// Icons only decorate: what they mean must also be there as text, visible or not.
impl From<Icon> for Html {
    fn from(icon: Icon) -> Self {
        let stroke_width = if icon == Icon::More { "3.2" } else { "1.8" };
        html! {
            <svg
                class="i"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width={stroke_width}
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
            >
                <path d={icon.path()} />
            </svg>
        }
    }
}
