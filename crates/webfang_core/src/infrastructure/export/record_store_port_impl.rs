//! `RecordStorePort` implementation for the file-backed [`RecordStore`].
//!
//! A thin delegation layer: the port is the application's seam, the inherent
//! methods are the file-backed implementation. Split out so each file stays a
//! cohesive unit under the 500-line rule.

use crate::domain::exporter::{DomainRecords, RecordStoreError, RecordStorePort};
use crate::domain::url_validation::DedupQueryPolicy;

use super::RecordStore;

impl RecordStorePort for RecordStore {
    fn update(
        &self,
        mutate: &mut dyn FnMut(&mut DomainRecords) -> Result<(), RecordStoreError>,
    ) -> Result<(), RecordStoreError> {
        RecordStore::update(self, mutate)
    }

    fn save(&self, records: &DomainRecords) -> Result<(), RecordStoreError> {
        RecordStore::save(self, records)
    }

    fn load(&self) -> Result<DomainRecords, RecordStoreError> {
        RecordStore::load(self)
    }

    fn load_or_init(&self) -> Result<DomainRecords, RecordStoreError> {
        RecordStore::load_or_init(self)
    }

    fn dedup_query_policy(&self) -> DedupQueryPolicy {
        RecordStore::dedup_query_policy(self)
    }
}
