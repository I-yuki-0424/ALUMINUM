//! A bot's kit (pure): the items of its area's steps in the order they are first BUILT, split into what the pack holds, what goes into the
//! shulker boxes it carries, and the rest ("unsecured": fetched later, again in first-use order). A dirt chest nearer than the iron one
//! does not put dirt first when iron is placed first.

/// (item, count) in first-use order.
pub type List = Vec<(String, f64)>;

/// The items of `items` (one per step, None: the step uses no item) in the order of their first use, each with its total count.
pub fn first_use<'a>(items: impl IntoIterator<Item = Option<&'a str>>) -> List {
    let mut out: List = Vec::new();
    let mut at: std::collections::HashMap<&'a str, usize> = Default::default();
    for it in items.into_iter().flatten() {
        match at.get(it) {
            Some(&i) => out[i].1 += 1.0,
            None => {
                at.insert(it, out.len());
                out.push((it.to_string(), 1.0));
            }
        }
    }
    out
}

/// The kit split: the pack's part, each carried box's part (27 slots each), the unsecured rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kit {
    pub pack: List,
    pub boxes: Vec<List>,
    pub unsecured: List,
}

impl Kit {
    /// What the kit fetches now (pack and boxes), summed per item, first-use order.
    pub fn fetched(&self) -> List {
        let mut out: List = Vec::new();
        for (k, n) in self.pack.iter().chain(self.boxes.iter().flatten()) {
            match out.iter_mut().find(|e| &e.0 == k) {
                Some(e) => e.1 += n,
                None => out.push((k.clone(), *n)),
            }
        }
        out
    }
}

fn push(l: &mut List, k: &str, n: f64) {
    match l.iter_mut().find(|e| e.0 == k) {
        Some(e) => e.1 += n,
        None => l.push((k.to_string(), n)),
    }
}

/// Splits `list` (first-use order) over `pack_slots` free pack slots and `boxes` shulker boxes (each box takes one pack slot and holds 27
/// stacks). `stack(item)` is the item's stack size. Whole stacks are counted; an item may be split over pack, boxes and the unsecured rest.
pub fn split(
    list: &[(String, f64)],
    stack: &dyn Fn(&str) -> f64,
    pack_slots: usize,
    boxes: usize,
) -> Kit {
    let boxes = boxes.min(pack_slots);
    let mut k = Kit {
        boxes: vec![Vec::new(); boxes],
        ..Kit::default()
    };
    // containers in fill order: the pack, then each box
    let mut room: Vec<usize> = std::iter::once(pack_slots - boxes)
        .chain(std::iter::repeat_n(27, boxes))
        .collect();
    let mut c = 0;
    for (it, n) in list {
        let s = stack(it).max(1.0);
        let mut left = *n;
        while left > 0.0 && c < room.len() {
            if room[c] == 0 {
                c += 1;
                continue;
            }
            let fit = (room[c] as f64 * s).min(left);
            let slots = (fit / s).ceil() as usize;
            room[c] -= slots.min(room[c]);
            if c == 0 {
                push(&mut k.pack, it, fit);
            } else {
                push(&mut k.boxes[c - 1], it, fit);
            }
            left -= fit;
        }
        if left > 0.0 {
            push(&mut k.unsecured, it, left);
        }
    }
    k
}

/// The pack's kit: the items of the longest run of the next steps (`items`, one per step) whose extra stacks fit `slots` free slots, in
/// first-use order, each as the TOTAL the pack should hold (what it holds now, `have`, plus whole stacks: a slot taken is filled). Also the
/// number of steps it covers. The steps after it are the unsecured rest (fetched by the next trip).
pub fn horizon<'a>(
    items: impl IntoIterator<Item = Option<&'a str>>,
    have: &dyn Fn(&str) -> f64,
    stack: &dyn Fn(&str) -> f64,
    slots: usize,
) -> (List, usize) {
    let mut uses: List = Vec::new();
    let mut used = 0usize;
    let mut steps = 0usize;
    let extra = |it: &str, u: f64| -> usize {
        let s = stack(it).max(1.0);
        let room = (have(it) / s).ceil() * s;
        ((u - room).max(0.0) / s).ceil() as usize
    };
    for it in items {
        if let Some(it) = it {
            let k = uses.iter().position(|e| e.0 == it);
            let u0 = k.map_or(0.0, |k| uses[k].1);
            let d = extra(it, u0 + 1.0) - extra(it, u0);
            if used + d > slots {
                break;
            }
            used += d;
            match k {
                Some(k) => uses[k].1 += 1.0,
                None => uses.push((it.to_string(), 1.0)),
            }
        }
        steps += 1;
    }
    let out = uses
        .into_iter()
        .filter_map(|(it, u)| {
            let s = stack(&it).max(1.0);
            let h = have(&it);
            let n = extra(&it, u);
            (u > h).then(|| (it, ((h / s).ceil() + n as f64) * s))
        })
        .collect();
    (out, steps)
}

/// The pack's kit as exact counts (the line executor's trip, `supply::FetchOpts::exact`): the window is `horizon`'s run of the next steps,
/// and each item of the window is asked for as the TOTAL its steps use (no whole-stack top-up: a kind the stock holds in one stack is
/// not emptied by the first bot that asks). Items outside the window are never asked for; items the pack already holds enough of are
/// left out. Returns the list (first-use order) and the number of steps covered.
pub fn window<'a>(
    items: &[Option<&'a str>],
    have: &dyn Fn(&str) -> f64,
    stack: &dyn Fn(&str) -> f64,
    slots: usize,
) -> (List, usize) {
    let (_, covered) = horizon(items.iter().copied(), have, stack, slots);
    let out = first_use(items[..covered.min(items.len())].iter().copied())
        .into_iter()
        .filter(|(it, u)| *u > have(it))
        .collect();
    (out, covered)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(it: &str) -> f64 {
        if it.ends_with("_pickaxe") {
            1.0
        } else if it == "ender_pearl" {
            16.0
        } else {
            64.0
        }
    }

    #[test]
    fn build_line_kit_first_use_order() {
        // iron is placed first: it comes first although dirt is used more
        let steps = [
            Some("iron_block"),
            None,
            Some("dirt"),
            Some("dirt"),
            Some("iron_block"),
            Some("glass"),
            Some("dirt"),
        ];
        let l = first_use(steps.iter().copied());
        assert_eq!(
            l,
            vec![
                ("iron_block".into(), 2.0),
                ("dirt".into(), 3.0),
                ("glass".into(), 1.0)
            ]
        );
    }

    #[test]
    fn build_line_kit_horizon_fits_the_pack() {
        // 2 free slots: iron (2 uses, 1 slot), then dirt (70 uses: 2 slots) does not fit: the kit covers the first 2 steps... until dirt overflows
        let steps = [
            Some("iron_block"),
            Some("iron_block"),
            Some("dirt"),
            Some("glass"),
        ];
        let none = |_: &str| 0.0;
        let (k, n) = horizon(steps.iter().copied(), &none, &st, 2);
        assert_eq!(k, vec![("iron_block".into(), 64.0), ("dirt".into(), 64.0)]);
        assert_eq!(n, 3, "glass needs a third slot");
        // what the pack holds counts: 10 iron carried, its stack has room, no slot needed for it
        let have = |it: &str| if it == "iron_block" { 10.0 } else { 0.0 };
        let (k, n) = horizon(steps.iter().copied(), &have, &st, 1);
        assert_eq!(k, vec![("dirt".into(), 64.0)]);
        assert_eq!(n, 3);
        // enough carried: nothing to fetch, every step covered
        let lots = |_: &str| 64.0;
        let (k, n) = horizon(steps.iter().copied(), &lots, &st, 0);
        assert!(k.is_empty());
        assert_eq!(n, 4);
    }

    #[test]
    fn build_line_kit_shulker_split_and_unsecured() {
        // 3 pack slots, 1 box: the pack keeps 2 slots, the box 27
        let l: List = vec![
            ("iron_block".into(), 100.0),
            ("dirt".into(), 27.0 * 64.0),
            ("glass".into(), 10.0),
        ];
        let k = split(&l, &st, 3, 1);
        assert_eq!(k.pack, vec![("iron_block".into(), 100.0)]);
        // the box: dirt fills its 27 slots exactly (1,728 = 27 stacks)
        assert_eq!(k.boxes, vec![vec![("dirt".into(), 27.0 * 64.0)]]);
        assert_eq!(k.unsecured, vec![("glass".into(), 10.0)]);
        assert_eq!(
            k.fetched(),
            vec![("iron_block".into(), 100.0), ("dirt".into(), 1728.0)]
        );
        // no box: everything past the pack is unsecured, in first-use order
        let k = split(&l, &st, 2, 0);
        assert_eq!(k.pack, vec![("iron_block".into(), 100.0)]);
        assert_eq!(
            k.unsecured,
            vec![("dirt".into(), 1728.0), ("glass".into(), 10.0)]
        );
        // a split stack: 65 dirt take two slots
        let k = split(&[("dirt".into(), 65.0), ("glass".into(), 1.0)], &st, 2, 0);
        assert_eq!(k.pack, vec![("dirt".into(), 65.0)]);
        assert_eq!(k.unsecured, vec![("glass".into(), 1.0)]);
        // unstackables one slot each; more boxes than slots are capped
        let k = split(&[("diamond_pickaxe".into(), 3.0)], &st, 2, 5);
        assert_eq!(k.boxes.len(), 2);
        assert_eq!(k.boxes[0], vec![("diamond_pickaxe".into(), 3.0)]);
    }

    #[test]
    fn build_line_kit_window_exact_counts() {
        // 3 slots: the window covers steps whose extra stacks fit; counts are what the window uses, not whole stacks, and the kinds
        // after the window (gold) are not asked for
        let steps = [
            Some("sticky_piston"),
            Some("sticky_piston"),
            Some("dirt"),
            None,
            Some("sticky_piston"),
            Some("stone"),
            Some("gold_block"),
        ];
        let have = |it: &str| if it == "dirt" { 5.0 } else { 0.0 };
        let (l, covered) = window(&steps, &have, &st, 2);
        assert_eq!(covered, 6);
        assert_eq!(
            l,
            vec![
                ("sticky_piston".to_string(), 3.0),
                ("stone".to_string(), 1.0)
            ]
        );
        // everything held: nothing asked
        let all = |_: &str| 64.0;
        assert_eq!(window(&steps, &all, &st, 0).0, Vec::new());
    }
}
