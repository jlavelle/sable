//! The same sample departure appears in three independently runnable forms.
use SableElement as El;
use TextRole::*;
use sable::prelude::*;

pub fn heading(title: &str, compact: bool) -> El {
    if compact {
        El::spread(
            El::typeset(Heading, title),
            El::typeset(Label, "IC 108  ·  07:18"),
        )
    } else {
        El::spaced_stack(
            5.,
            vec![
                El::typeset(Label, "IC 108    /    Zürich HB to Basel SBB    /    07:18"),
                El::typeset(Title, title),
            ],
        )
    }
}

pub fn time(minutes: u8) -> String {
    let at = 7 * 60 + 18 - u16::from(minutes);
    format!("{:02}:{:02}", at / 60, at % 60)
}

pub fn card(child: El) -> El {
    El::surface(SurfaceRole::Card, El::padded(child))
}

pub fn page(content: El) -> El {
    El::centered_fill(534., El::padded_fill(El::fill_stack(vec![content])))
}
