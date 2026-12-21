//! The editors' check for parameter changes (GPU editor every frame period, web
//! editor every refresh): read every value and compare it with the last one.

/// The last values an editor showed, and the instance's parameter epoch at that
/// time (see [`InstanceHandle::params_epoch`](crate::InstanceHandle::params_epoch)).
/// An unchanged epoch means no value moved, and nothing is read.
#[derive(Debug, Clone)]
pub struct ParamWatch {
    last: Vec<f64>,
    epoch: Option<u64>,
}

impl ParamWatch {
    /// Starts from `values` (what the editor shows now).
    pub fn new(values: Vec<f64>) -> Self {
        Self {
            last: values,
            epoch: None,
        }
    }

    /// The values of the last check.
    pub fn values(&self) -> &[f64] {
        &self.last
    }

    /// Reads every value with `get(slot)` and calls `changed(slot, value)` for those
    /// that differ from the last check. Returns whether any did. `epoch` is the
    /// instance's epoch, read **before** the values (None when unknown: always read).
    pub fn check(
        &mut self,
        epoch: Option<u64>,
        mut get: impl FnMut(usize) -> f64,
        mut changed: impl FnMut(usize, f64),
    ) -> bool {
        if epoch.is_some() && epoch == self.epoch {
            return false;
        }
        let mut any = false;
        for (slot, last) in self.last.iter_mut().enumerate() {
            let v = get(slot);
            if v.to_bits() != last.to_bits() {
                *last = v;
                any = true;
                changed(slot, v);
            }
        }
        self.epoch = epoch;
        any
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_changes_once_and_skips_on_an_unchanged_epoch() {
        let mut values = vec![0.0, 0.5, 1.0];
        let mut w = ParamWatch::new(values.clone());
        let mut seen = Vec::new();
        assert!(!w.check(Some(1), |i| values[i], |s, _| seen.push(s)));
        values[1] = 0.25;
        // Same epoch: not read at all (the caller promises nothing moved).
        assert!(!w.check(Some(1), |i| values[i], |s, _| seen.push(s)));
        assert!(w.check(Some(2), |i| values[i], |s, _| seen.push(s)));
        assert_eq!(seen, vec![1]);
        // No epoch: always read.
        values[0] = 0.75;
        assert!(w.check(None, |i| values[i], |s, _| seen.push(s)));
        assert_eq!(seen, vec![1, 0]);
    }
}
