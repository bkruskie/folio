//! Core tables shared by the app database and every project database.
//! Owner modules (project, assets, sources, …) append their own migrations after these.

use storage::Migration;

pub const CORE_V1: Migration = Migration {
    version: 1,
    name: "core_outbox_and_idempotency",
    sql: "
        CREATE TABLE outbox (
            sequence     INTEGER PRIMARY KEY AUTOINCREMENT,
            event_id     TEXT NOT NULL UNIQUE,
            envelope     TEXT NOT NULL,
            created_at   INTEGER NOT NULL,
            delivered_at INTEGER
        );
        CREATE INDEX outbox_undelivered ON outbox (sequence) WHERE delivered_at IS NULL;

        CREATE TABLE idempotency (
            actor        TEXT NOT NULL,
            command_type TEXT NOT NULL,
            key          TEXT NOT NULL,
            payload_hash TEXT NOT NULL,
            result       TEXT NOT NULL,
            created_at   INTEGER NOT NULL,
            PRIMARY KEY (actor, command_type, key)
        );
    ",
};

/// Migrations every database starts with.
pub const CORE: &[Migration] = &[CORE_V1];

/// The app database: core tables, then app-level owner modules in order.
/// Released migrations never change; new ones are appended.
pub const APP: &[Migration] = &[
    CORE_V1,
    crate::settings::SETTINGS_V1,
    crate::audit::migration(3),
    crate::project::REGISTRY_V1,
    crate::tasks::TASKS_V1,
    crate::models::MODELS_V1,
    crate::models::BENCHMARKS_V1,
    crate::models::APPEARANCE_V1,
    crate::models::NICKNAME_V1,
    crate::capture::CAPTURE_APP_V1,
    crate::vision::PROJECTORS_V1,
    crate::reference::PACKS_APP_V1,
    crate::people::PEOPLE_APP_V1,
    crate::group::GROUP_APP_V2,
    crate::find::FIND_APP_V1,
    crate::problems::PROBLEMS_APP_V1,
    crate::feedback::FEEDBACK_APP_V1,
    crate::problems::PROBLEMS_APP_V2,
    crate::feedback::FEEDBACK_APP_V2,
];

/// Every project database.
pub const PROJECT: &[Migration] = &[
    CORE_V1,
    crate::audit::migration(2),
    crate::assets::ASSETS_V1,
    crate::search::SEARCH_V1,
    crate::assets::ASSETS_V2_PAGES,
    crate::project::VISITS_V1,
    crate::research::RESEARCH_V1,
    crate::claims::CLAIMS_V1,
    crate::provenance::PROVENANCE_V1,
    crate::learning::LEARNING_V1,
    crate::capture::CAPTURES_V1,
    crate::documents::DOCUMENTS_V1,
    crate::citecheck::CITECHECK_V1,
    crate::assistant::ASSISTANT_V1,
    crate::vision::VISION_V1,
    crate::annotations::SOURCE_VIEWER_V1,
    crate::comments::COMMENTS_V1,
    crate::retrieval::ASSIST_V2,
    crate::assignment::ASSIGNMENT_V1,
    crate::comments::REVIEW_COMMENTS_V2,
    crate::sourcedetails::SOURCE_DETAILS_V1,
    crate::originality::ORIGINALITY_V1,
    crate::writing::WRITING_V1,
    crate::sourcedetails::SOURCE_DETAILS_V2,
    crate::claims::CLAIM_LINKS_V2,
    crate::annotations::NOTE_HISTORY_V1,
    crate::compute::COMPUTE_V1,
    crate::reference::SPELLING_V1,
    crate::research::FOLLOWUPS_V1,
    crate::ocrwords::OCR_WORDS_V1,
    crate::learning::LEARNING_V2,
    crate::people::PEOPLE_PROJECT_V1,
    crate::group::GROUP_PROJECT_V2,
    crate::learning::LEARNING_V3,
    crate::find::FIND_V1,
    crate::assets::ASSETS_V4_TYPES,
    crate::sourcemgr::SOURCE_MANAGER_V1,
    crate::comments::COMMENTS_V3,
    crate::roles::ROLES_PROJECT_V1,
    crate::feedback::import::FEEDBACK_PROJECT_V1,
    crate::comments::COMMENTS_V4,
    crate::comments::COMMENTS_V5,
];

/// Schema version of a fully migrated app database.
pub const APP_DB_VERSION: u32 = APP.len() as u32;
/// Schema version of a fully migrated project database.
pub const PROJECT_DB_VERSION: u32 = PROJECT.len() as u32;
