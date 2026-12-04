//! Antigravity CLI (`agy`) installed-app OAuth client, used to refresh any saved account's access token.
//!
//! Source: extracted on 2026-12-04 from the `agy.exe` 1.5.23 binary (Windows amd64); the client id is the
//! one the sign-in link printed by `agy acp --login` carries. Verified the same day: a `refresh_token`
//! grant at `https://oauth2.googleapis.com/token` with this pair and a saved account's refresh token
//! returned 200 with an `access_token`. Both values already ship inside the publicly downloadable binary.
//! The app checks at startup that the installed binary still contains `CLIENT_ID` (Task 18).

/// OAuth client id of the Antigravity CLI consumer sign-in (extracted from `agy.exe` 1.5.23, 2026-12-04).
pub const CLIENT_ID: &str = "1071006060591-tmhssin2h21lcre235vtolojh4g403ep.apps.googleusercontent.com";

/// OAuth client secret paired with [`CLIENT_ID`] (extracted from `agy.exe` 1.5.23, 2026-12-04).
pub const CLIENT_SECRET: &str = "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";
