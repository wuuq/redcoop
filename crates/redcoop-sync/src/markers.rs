use redcoop_protocol::{GpsRoute, MapMarker, MarkerSyncDelta};
use std::collections::HashMap;

/// Tracks authoritative map markers (main story blips, stranger icons, objective areas,
/// companion blips, custom waypoints, and GPS multi-routes) and computes compact diffs.
#[derive(Debug, Default, Clone)]
pub struct MarkerReconciler {
    revision: u64,
    markers: HashMap<u64, MapMarker>,
    gps_route: Option<GpsRoute>,
}

impl MarkerReconciler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn markers(&self) -> &HashMap<u64, MapMarker> {
        &self.markers
    }

    pub fn gps_route(&self) -> Option<&GpsRoute> {
        self.gps_route.as_ref()
    }

    /// Host-side: compute a delta from a newly scanned list of active RDR2 blips/markers.
    /// Returns `None` if nothing changed.
    pub fn diff_from_scan(
        &mut self,
        scanned: Vec<MapMarker>,
        scanned_route: Option<GpsRoute>,
    ) -> Option<MarkerSyncDelta> {
        let mut next_map: HashMap<u64, MapMarker> = HashMap::with_capacity(scanned.len());
        let mut upserted = Vec::new();
        for m in scanned {
            let changed = match self.markers.get(&m.id) {
                None => true,
                Some(prev) => !markers_approx_eq(prev, &m),
            };
            if changed {
                upserted.push(m.clone());
            }
            next_map.insert(m.id, m);
        }

        let mut removed_ids = Vec::new();
        for &old_id in self.markers.keys() {
            if !next_map.contains_key(&old_id) {
                removed_ids.push(old_id);
            }
        }

        let route_changed = self.gps_route != scanned_route;
        if upserted.is_empty() && removed_ids.is_empty() && !route_changed {
            return None;
        }

        self.revision += 1;
        self.markers = next_map;
        if route_changed {
            self.gps_route = scanned_route.clone();
        }

        Some(MarkerSyncDelta {
            revision: self.revision,
            full_replace: false,
            upserted,
            removed_ids,
            gps_route: if route_changed { scanned_route } else { None },
        })
    }

    /// Build a complete snapshot for newly joined peers or full reconciliation.
    pub fn full_snapshot(&self) -> MarkerSyncDelta {
        MarkerSyncDelta {
            revision: self.revision,
            full_replace: true,
            upserted: self.markers.values().cloned().collect(),
            removed_ids: Vec::new(),
            gps_route: self.gps_route.clone(),
        }
    }

    /// Client-side: apply an incoming `MarkerSyncDelta` and return which marker IDs
    /// must be created/updated and which must be deleted in RDR2's MAP native layer.
    pub fn apply_delta(&mut self, delta: MarkerSyncDelta) -> (Vec<MapMarker>, Vec<u64>, Option<GpsRoute>) {
        if delta.revision <= self.revision && !delta.full_replace {
            return (Vec::new(), Vec::new(), None);
        }
        self.revision = delta.revision;

        let mut removed = Vec::new();
        if delta.full_replace {
            let incoming_ids: std::collections::HashSet<u64> =
                delta.upserted.iter().map(|m| m.id).collect();
            for &old_id in self.markers.keys() {
                if !incoming_ids.contains(&old_id) {
                    removed.push(old_id);
                }
            }
            self.markers.clear();
        } else {
            for id in delta.removed_ids {
                if self.markers.remove(&id).is_some() {
                    removed.push(id);
                }
            }
        }

        for m in &delta.upserted {
            self.markers.insert(m.id, m.clone());
        }

        if let Some(route) = &delta.gps_route {
            self.gps_route = Some(route.clone());
        }

        (delta.upserted, removed, delta.gps_route)
    }
}

fn markers_approx_eq(a: &MapMarker, b: &MapMarker) -> bool {
    a.kind == b.kind
        && a.sprite_hash == b.sprite_hash
        && a.modifier_hash == b.modifier_hash
        && a.blip_style_hash == b.blip_style_hash
        && a.label == b.label
        && a.flash == b.flash
        && a.route_enabled == b.route_enabled
        && (a.radius - b.radius).abs() < 0.25
        && a.pos.distance_sq(b.pos) < 0.25
}
