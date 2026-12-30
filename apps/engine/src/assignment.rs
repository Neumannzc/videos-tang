//! A mandatory asset consumes one position, not the first position
//! encountered in the request. Match the graph first. Only content
//! conflicts (near-duplicates or length) need a bounded search.
use crate::{analysis::similar, common::*};
use std::collections::HashSet;

fn duration(h: &V) -> i64 {
    h.n("end", 0) - h.n("start", 0)
}
fn augment(
    k: usize,
    edges: &[Vec<usize>],
    owners: &mut [Option<usize>],
    seen: &mut [bool],
) -> bool {
    for &n in &edges[k] {
        if !seen[n] && owners[n].is_none() {
            owners[n] = Some(k);
            return true;
        }
    }
    for &n in &edges[k] {
        if seen[n] {
            continue;
        }
        seen[n] = true;
        if let Some(old) = owners[n] {
            if augment(old, edges, owners, seen) {
                owners[n] = Some(k);
                return true;
            }
        }
    }
    false
}

struct Match<'a> {
    // An edge contains a slot and the choices for that asset and slot.
    edges: Vec<Vec<usize>>,
    pinned: Vec<&'a str>,
    pools: Vec<Vec<&'a V>>,
    order: Vec<usize>,
    target: i64,
    cancel: &'a Cancel,
}
impl<'a> Match<'a> {
    fn greedy(&self, owners: &[Option<usize>], longest: bool) -> Option<Vec<Option<&'a V>>> {
        let mut used = HashSet::new();
        let mut slots = vec![None; owners.len()];
        let mut order = self.order.clone();
        order.sort_by_key(|n| owners[*n].unwrap_or(usize::MAX));
        for n in order {
            let required = owners[n].map(|index| self.pinned[index]);
            let mut best = None;
            for &h in &self.pools[n] {
                if required.is_some_and(|k| h["asset"] != k) || !free(&slots, h) {
                    continue;
                }
                let enough = |x: &V| duration(x) * owners.len() as i64 >= self.target;
                if best.is_none_or(|old| (longest || !enough(old)) && duration(h) > duration(old)) {
                    best = Some(h);
                }
                if !longest && enough(h) && !used.contains(h.s("asset")) {
                    best = Some(h);
                    break;
                }
            }
            if let Some(h) = best {
                used.insert(h.s("asset"));
                slots[n] = Some(h);
            } else if required.is_some() {
                return None;
            }
        }
        Some(slots)
    }

    fn search(
        &self,
        depth: usize,
        slots: &mut Vec<Option<&'a V>>,
        best: &mut Best<'a>,
        budget: &mut usize,
    ) -> Result<bool> {
        self.cancel.check()?;
        if *budget == 0 {
            return Ok(false);
        }
        *budget -= 1;
        let k = self.pinned.get(depth);
        let fallback;
        let options = if k.is_some() {
            &self.edges[depth]
        } else {
            let Some(n) = self.order.iter().find(|&&n| slots[n].is_none()) else {
                return Ok(best.consider(slots, self.target));
            };
            fallback = vec![*n];
            &fallback
        };
        for &n in options {
            if slots[n].is_some() {
                continue;
            }
            for &h in &self.pools[n] {
                if *budget == 0 {
                    return Ok(false);
                }
                *budget -= 1;
                if k.is_some_and(|asset| h["asset"] != *asset) || !free(slots, h) {
                    continue;
                }
                slots[n] = Some(h);
                if self.search(depth + 1, slots, best, budget)? {
                    return Ok(true);
                }
                slots[n] = None;
            }
        }
        // Keep a feasible short version if no complete selection was found.
        if k.is_none() {
            best.consider(slots, self.target);
        }
        Ok(false)
    }
}
fn free(slots: &[Option<&V>], h: &V) -> bool {
    slots
        .iter()
        .flatten()
        .all(|v| !similar(v.s("hash"), h.s("hash")))
}
#[derive(Default)]
struct Best<'a> {
    slots: Vec<Option<&'a V>>,
    score: (usize, i64),
}
impl<'a> Best<'a> {
    fn consider(&mut self, slots: &[Option<&'a V>], target: i64) -> bool {
        let count = slots.iter().flatten().count();
        let sum = slots.iter().flatten().map(|h| duration(h)).sum::<i64>();
        if self.slots.is_empty() || (count, sum) > self.score {
            self.slots = slots.to_vec();
            self.score = (count, sum);
        }
        count == slots.len() && sum >= target
    }
}

pub fn select(
    groups: &[Vec<V>],
    required: &[String],
    first: &str,
    opening: &[V],
    count: usize,
    target: i64,
    c: &Cancel,
) -> Result<Vec<Option<V>>> {
    let group = |n: usize| n * groups.len() / count;
    let mut pools = vec![];
    let mut quotas = vec![0; groups.len()];
    for n in 0..count {
        let pool = if n == 0 && !opening.is_empty() {
            opening
        } else {
            &groups[group(n)]
        };
        pools.push(pool.iter().collect::<Vec<_>>());
        quotas[group(n)] += 1;
    }
    let scarcity = |n: usize| pools[n].len() as f64 / quotas[group(n)] as f64;
    let mut order: Vec<_> = (0..count).collect();
    order.sort_by(|&a, &b| scarcity(a).total_cmp(&scarcity(b)));
    let mut choices = vec![];
    for key in required {
        c.check()?;
        let mut edges = vec![];
        for &n in &order {
            if !first.is_empty() && ((key == first) != (n == 0)) {
                continue;
            }
            if let Some(hit) = pools[n].iter().find(|h| h["asset"] == *key) {
                edges.push((n, hit.f("score", 0.)));
            }
        }
        edges.sort_by(|a, b| {
            scarcity(a.0)
                .total_cmp(&scarcity(b.0))
                .then_with(|| b.1.total_cmp(&a.1))
        });
        choices.push((
            key.as_str(),
            edges.into_iter().map(|(n, _)| n).collect::<Vec<_>>(),
        ));
    }
    choices.sort_by_key(|(k, edges)| (*k != first, edges.len(), *k));
    let (pinned, edges): (Vec<_>, Vec<_>) = choices.into_iter().unzip();
    let mut owners = vec![None; count];
    for k in 0..pinned.len() {
        ensure!(
            augment(k, &edges, &mut owners, &mut vec![false; count]),
            "必用原片无法同时匹配这些分镜，请检查关键词、画质或已用素材筛选"
        );
    }
    let mut plan = Match {
        edges,
        pinned,
        pools,
        order,
        target,
        cancel: c,
    };
    let mut best = Best::default();
    for longest in [false, true] {
        if let Some(slots) = plan.greedy(&owners, longest) {
            if best.consider(&slots, target) {
                break;
            }
        }
    }
    if best.score.0 < count || best.score.1 < target {
        // Try alternate placements and shots without enumerating every
        // permutation of a 100-position production. Cancellation is checked
        // at every branching point.
        let upper = plan
            .pools
            .iter()
            .map(|pool| pool.iter().map(|v| duration(v)).max().unwrap_or(0))
            .sum::<i64>();
        if best.score.0 < count || upper >= target {
            for pool in &mut plan.pools {
                pool.sort_by_key(|v| std::cmp::Reverse(duration(v)));
            }
            let mut budget = 150_000;
            plan.search(0, &mut vec![None; count], &mut best, &mut budget)?;
            ensure!(
                !best.slots.is_empty() || budget > 0,
                "必用原片去重组合过多，已达到搜索上限，请缩小候选范围"
            );
        }
    }
    ensure!(
        !best.slots.is_empty(),
        "必用原片的可用镜头过于相似，请更换素材或调整分镜"
    );
    Ok(best.slots.into_iter().map(|h| h.cloned()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hit(k: &str, hash: &str, ms: i64) -> V {
        json!({"asset":k,"hash":hash,"start":0,"end":ms})
    }
    // All 512 bipartite graphs on three slots and three mandatory assets.
    // Compare every order against an independent exhaustive feasibility test.
    #[test]
    fn every_small_graph_is_independent_of_request_order() {
        let keys = ["a", "b", "c"];
        let permutations = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ];
        for mask in 0u16..512 {
            let allows = |i: usize, k: usize| mask & (1 << (i * 3 + k)) != 0;
            let groups = (0..3)
                .map(|i| {
                    (0..3)
                        .filter(|&k| allows(i, k))
                        .map(|k| hit(keys[k], keys[k], 1000))
                        .collect()
                })
                .collect::<Vec<_>>();
            for first in ["", "a"] {
                let possible = permutations.iter().any(|p| {
                    (first.is_empty() || keys[p[0]] == first)
                        && p.iter().enumerate().all(|(n, &k)| allows(n, k))
                });
                for perm in permutations {
                    let required = perm.map(|k| keys[k].to_owned());
                    let answer = select(&groups, &required, first, &[], 3, 3000, &Cancel::new());
                    assert_eq!(
                        answer.is_ok(),
                        possible,
                        "mask={mask} first={first} input={perm:?}"
                    );
                    if let Ok(slots) = answer {
                        let got = slots
                            .iter()
                            .map(|x| x.as_ref().unwrap().s("asset"))
                            .collect::<Vec<_>>();
                        assert!(first.is_empty() || got[0] == first);
                        assert_eq!(got.iter().collect::<HashSet<_>>().len(), 3);
                        for (n, k) in got.into_iter().enumerate() {
                            assert!(groups[n].iter().any(|h| h["asset"] == k));
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn duplicates_need_reassignment() {
        let g = vec![
            vec![hit("a", "x", 500), hit("b", "y", 500)],
            vec![hit("b", "x", 500), hit("a", "z", 500)],
        ];
        let slots = select(
            &g,
            &["a".into(), "b".into()],
            "",
            &[],
            2,
            1000,
            &Cancel::new(),
        )
        .unwrap();
        assert_eq!(slots[0].as_ref().unwrap()["asset"], "b");
    }
    #[test]
    fn longer_assignment() {
        let g = vec![
            vec![hit("a", "x", 200), hit("b", "y", 800)],
            vec![hit("b", "w", 200), hit("a", "z", 800)],
        ];
        let slots = select(
            &g,
            &["b".into(), "a".into()],
            "",
            &[],
            2,
            1500,
            &Cancel::new(),
        )
        .unwrap();
        assert_eq!(slots[0].as_ref().unwrap()["asset"], "b");
    }
}
