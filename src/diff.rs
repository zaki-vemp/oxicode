//! Local diff: current buffer vs. last saved snapshot.
//!
//! A bounded Myers O(ND) diff over lines. Large inputs fall back to a fast
//! prefix/suffix trim so the UI never hangs on huge files.

/// One row of a two-sided diff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffRow {
    pub tag: DiffTag,
    /// 0-based line number in the old (saved) text.
    pub old_no: Option<usize>,
    /// 0-based line number in the new (current) text.
    pub new_no: Option<usize>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffTag {
    Equal,
    Delete,
    Insert,
}

const MYERS_MAX_LINES: usize = 20_000;
const MYERS_MAX_EDIT_DIST: isize = 1_200;

/// Diff `old` against `new`, returning rows in display order.
pub fn diff_lines(old: &[String], new: &[String]) -> Vec<DiffRow> {
    // Cheap fast path.
    if old == new {
        return old
            .iter()
            .enumerate()
            .map(|(i, l)| DiffRow {
                tag: DiffTag::Equal,
                old_no: Some(i),
                new_no: Some(i),
                text: l.clone(),
            })
            .collect();
    }
    // Trim common prefix/suffix so Myers only sees the changed middle.
    let mut pre = 0;
    while pre < old.len() && pre < new.len() && old[pre] == new[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < old.len() - pre
        && suf < new.len() - pre
        && old[old.len() - 1 - suf] == new[new.len() - 1 - suf]
    {
        suf += 1;
    }
    let mid_old = &old[pre..old.len() - suf];
    let mid_new = &new[pre..new.len() - suf];

    let mid = if mid_old.len() + mid_new.len() > MYERS_MAX_LINES {
        naive_rows(mid_old, mid_new)
    } else {
        myers_rows(mid_old, mid_new).unwrap_or_else(|| naive_rows(mid_old, mid_new))
    };

    let mut rows = Vec::with_capacity(old.len().max(new.len()));
    for (i, l) in old[..pre].iter().enumerate() {
        rows.push(DiffRow {
            tag: DiffTag::Equal,
            old_no: Some(i),
            new_no: Some(i),
            text: l.clone(),
        });
    }
    let mut o = pre;
    let mut n = pre;
    for m in mid {
        match m.tag {
            DiffTag::Equal => {
                rows.push(DiffRow {
                    tag: DiffTag::Equal,
                    old_no: Some(o),
                    new_no: Some(n),
                    text: m.text,
                });
                o += 1;
                n += 1;
            }
            DiffTag::Delete => {
                rows.push(DiffRow {
                    tag: DiffTag::Delete,
                    old_no: Some(o),
                    new_no: None,
                    text: m.text,
                });
                o += 1;
            }
            DiffTag::Insert => {
                rows.push(DiffRow {
                    tag: DiffTag::Insert,
                    old_no: None,
                    new_no: Some(n),
                    text: m.text,
                });
                n += 1;
            }
        }
    }
    for k in 0..suf {
        let i = old.len() - suf + k;
        let j = new.len() - suf + k;
        rows.push(DiffRow {
            tag: DiffTag::Equal,
            old_no: Some(i),
            new_no: Some(j),
            text: old[i].clone(),
        });
    }
    rows
}

/// Fallback for giant inputs: all old lines deleted, all new lines inserted.
fn naive_rows(old: &[String], new: &[String]) -> Vec<DiffRow> {
    let mut rows = Vec::with_capacity(old.len() + new.len());
    for l in old {
        rows.push(DiffRow {
            tag: DiffTag::Delete,
            old_no: None,
            new_no: None,
            text: l.clone(),
        });
    }
    for l in new {
        rows.push(DiffRow {
            tag: DiffTag::Insert,
            old_no: None,
            new_no: None,
            text: l.clone(),
        });
    }
    rows
}

/// Myers greedy diff on the trimmed middle. Returns `None` if edit distance
/// exceeds `MYERS_MAX_EDIT_DIST`, allowing a fast bounded fallback.
fn myers_rows(a: &[String], b: &[String]) -> Option<Vec<DiffRow>> {
    let n = a.len();
    let m = b.len();
    if n == 0 {
        return Some(
            b.iter()
                .map(|l| DiffRow {
                    tag: DiffTag::Insert,
                    old_no: None,
                    new_no: None,
                    text: l.clone(),
                })
                .collect(),
        );
    }
    if m == 0 {
        return Some(
            a.iter()
                .map(|l| DiffRow {
                    tag: DiffTag::Delete,
                    old_no: None,
                    new_no: None,
                    text: l.clone(),
                })
                .collect(),
        );
    }

    let max = (n + m).min(MYERS_MAX_EDIT_DIST as usize);
    let size = 2 * max + 1;
    let idx = |k: isize| (k + max as isize) as usize;
    let mut v = vec![0i32; size];
    let mut next_v = vec![0i32; size];
    // Store only the active triangular slice [-d..=d] per edit depth `d`
    // (d+1 elements since only same-parity diagonals are populated), cutting
    // worst-case Myers trace RAM by ~90% compared to full-width isize rows.
    let mut trace: Vec<Vec<i32>> = Vec::new();

    let mut found = None;
    'outer: for d in 0..=max as isize {
        let mut slice = Vec::with_capacity((d + 1) as usize);
        for k in (-d..=d).step_by(2) {
            let mut x = if k == -d || (k != d && v[idx(k - 1)] < v[idx(k + 1)]) {
                v[idx(k + 1)]
            } else {
                v[idx(k - 1)] + 1
            };
            let mut y = x - k as i32;
            while (x as usize) < n && (y as usize) < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            next_v[idx(k)] = x;
            slice.push(x);
            if (x as usize) >= n && (y as usize) >= m {
                trace.push(slice);
                found = Some(d);
                break 'outer;
            }
        }
        trace.push(slice);
        for k in (-d..=d).step_by(2) {
            v[idx(k)] = next_v[idx(k)];
        }
    }
    let d = found?;

    // Backtrack using compact triangular slices (`slice[(k + prev_d) / 2]`).
    let mut x = n as i32;
    let mut y = m as i32;
    let mut rev: Vec<DiffTag> = Vec::new();
    for dd in (1..=d).rev() {
        let prev_d = dd - 1;
        let prev = &trace[prev_d as usize];
        let prev_at = |diag: isize| -> i32 { prev[((diag + prev_d) / 2) as usize] };
        let k = (x - y) as isize;
        let prev_k = if k == -dd || (k != dd && prev_at(k - 1) < prev_at(k + 1)) {
            k + 1
        } else {
            k - 1
        };
        let prev_x = prev_at(prev_k);
        let prev_y = prev_x - prev_k as i32;
        while x > prev_x && y > prev_y {
            rev.push(DiffTag::Equal);
            x -= 1;
            y -= 1;
        }
        if x == prev_x {
            rev.push(DiffTag::Insert);
        } else {
            rev.push(DiffTag::Delete);
        }
        x = prev_x;
        y = prev_y;
    }
    while x > 0 && y > 0 {
        rev.push(DiffTag::Equal);
        x -= 1;
        y -= 1;
    }
    rev.reverse();

    // Emit rows.
    let mut rows = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    for tag in rev {
        match tag {
            DiffTag::Equal => {
                rows.push(DiffRow {
                    tag,
                    old_no: Some(i),
                    new_no: Some(j),
                    text: a[i].clone(),
                });
                i += 1;
                j += 1;
            }
            DiffTag::Delete => {
                rows.push(DiffRow {
                    tag,
                    old_no: Some(i),
                    new_no: None,
                    text: a[i].clone(),
                });
                i += 1;
            }
            DiffTag::Insert => {
                rows.push(DiffRow {
                    tag,
                    old_no: None,
                    new_no: Some(j),
                    text: b[j].clone(),
                });
                j += 1;
            }
        }
    }
    Some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn identical_text_is_all_equal() {
        let rows = diff_lines(&s(&["a", "b"]), &s(&["a", "b"]));
        assert!(rows.iter().all(|r| r.tag == DiffTag::Equal));
    }

    #[test]
    fn detects_insert_and_delete() {
        let rows = diff_lines(&s(&["a", "b", "c"]), &s(&["a", "x", "c", "d"]));
        let count = |t: DiffTag| rows.iter().filter(|r| r.tag == t).count();
        assert_eq!((count(DiffTag::Insert), count(DiffTag::Delete)), (2, 1));
        // Reconstruct new text from Equal+Insert rows.
        let rebuilt: Vec<&str> = rows
            .iter()
            .filter(|r| r.tag != DiffTag::Delete)
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(rebuilt, vec!["a", "x", "c", "d"]);
    }

    #[test]
    fn empty_old_is_all_insert() {
        let rows = diff_lines(&[], &s(&["a"]));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].tag, DiffTag::Insert);
        assert_eq!(rows[0].new_no, Some(0));
    }

    #[test]
    fn line_numbers_track_positions() {
        let rows = diff_lines(&s(&["a", "b"]), &s(&["a", "c"]));
        let del = rows.iter().find(|r| r.tag == DiffTag::Delete).unwrap();
        let ins = rows.iter().find(|r| r.tag == DiffTag::Insert).unwrap();
        assert_eq!(del.old_no, Some(1));
        assert_eq!(ins.new_no, Some(1));
    }

    #[test]
    fn triangular_myers_round_trips_medium_and_large_diffs() {
        let old: Vec<String> = (0..400).map(|i| format!("line-{i:04}")).collect();
        let mut new = old.clone();
        // Scattered deletes, replacements, and inserts across the whole file.
        new.drain(15..25);
        new[60] = "modified-60".into();
        new[180] = "modified-180".into();
        new.insert(240, "inserted-a".into());
        new.insert(241, "inserted-b".into());
        new.drain(310..335);
        new.push("tail-added".into());

        let rows = diff_lines(&old, &new);
        let rebuilt_old: Vec<String> = rows
            .iter()
            .filter(|r| r.tag != DiffTag::Insert)
            .map(|r| r.text.clone())
            .collect();
        let rebuilt_new: Vec<String> = rows
            .iter()
            .filter(|r| r.tag != DiffTag::Delete)
            .map(|r| r.text.clone())
            .collect();
        assert_eq!(rebuilt_old, old);
        assert_eq!(rebuilt_new, new);
        // Line numbers must stay monotonic and match indices.
        for r in &rows {
            if let Some(oi) = r.old_no {
                assert_eq!(old[oi], r.text);
            }
            if let Some(ni) = r.new_no {
                assert_eq!(new[ni], r.text);
            }
        }
    }
}
