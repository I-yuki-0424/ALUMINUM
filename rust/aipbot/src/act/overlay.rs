//! The bot's own predictions over the shared world: mineflayer writes a few cells into its world before the server says so (`bot.dig`'s finish
//! sets the dug cell to air, `_updateBlockState(pos, 0)`), and its physics and planners read them until the server's next update of that cell.
//! The shared store is never written by a prediction (BOT-RUST-v1 section 3); each bot keeps its own [`Overlay`], read in front of its
//! snapshot ([`Overlay::over`]). The client clears a cell when this bot's connection receives any update of it (block_change,
//! multi_block_change, a chunk of the column, an unload): [`Overlay::server_cell`], [`Overlay::server_column`].

use aipcore::world::World;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overlay {
    cells: Vec<([i32; 3], u32)>,
    /// cells a lane run clicked (they are in `cells` too): did the server answer for the cell on this connection?
    held: Vec<([i32; 3], bool)>,
}

impl Overlay {
    /// The bot predicts `state` at `cell` (the last prediction of a cell wins).
    pub fn predict(&mut self, cell: [i32; 3], state: u32) {
        self.server_cell(cell);
        self.cells.push((cell, state));
    }
    /// The same for a click of a lane run. The server's answer takes its place ([`Overlay::answer`]) until the shared store shows it: the store
    /// follows the connection of the column's primary, which can be many ticks behind this one (a long search of that bot holds its packets).
    pub fn predict_held(&mut self, cell: [i32; 3], state: u32) {
        self.predict(cell, state);
        self.held.push((cell, false));
    }
    /// The server says `state` for `cell` on this connection: a held cell shows it, any other prediction is gone.
    pub fn answer(&mut self, cell: [i32; 3], state: u32) {
        let Some(h) = self.held.iter_mut().find(|h| h.0 == cell) else {
            return self.server_cell(cell);
        };
        h.1 = true;
        if let Some(c) = self.cells.iter_mut().find(|c| c.0 == cell) {
            c.1 = state;
        }
    }
    /// What a cell shows before the shared store does, and whether the server said so.
    pub fn held(&self, x: i32, y: i32, z: i32) -> Option<(u32, bool)> {
        let s = self.get(x, y, z)?;
        let said = self.held.iter().any(|h| h.0 == [x, y, z] && h.1);
        Some((s, said))
    }
    /// The held cells the server has answered for.
    pub fn answered(&self) -> Vec<([i32; 3], u32)> {
        self.held
            .iter()
            .filter(|h| h.1)
            .filter_map(|h| Some((h.0, self.get(h.0[0], h.0[1], h.0[2])?)))
            .collect()
    }
    /// The server updated `cell` on this bot's connection: its prediction is gone.
    pub fn server_cell(&mut self, cell: [i32; 3]) {
        self.cells.retain(|c| c.0 != cell);
        self.held.retain(|c| c.0 != cell);
    }
    /// A chunk of column (cx, cz) arrived or the column was unloaded on this bot's connection.
    pub fn server_column(&mut self, cx: i32, cz: i32) {
        self.cells
            .retain(|c| (c.0[0] >> 4, c.0[2] >> 4) != (cx, cz));
        self.held
            .retain(|c| (c.0[0] >> 4, c.0[2] >> 4) != (cx, cz));
    }
    pub fn clear(&mut self) {
        self.cells.clear();
        self.held.clear();
    }
    pub fn len(&self) -> usize {
        self.cells.len()
    }
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
    pub fn get(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        self.cells.iter().find(|c| c.0 == [x, y, z]).map(|c| c.1)
    }
    /// The world as the bot sees it: its predictions in front of `inner` (a prediction in a column the bot does not hold reads as not loaded,
    /// as mineflayer's world ignores a write there).
    pub fn over<'a, W: World>(&'a self, inner: W) -> View<'a, W> {
        View { o: self, inner }
    }
}

pub struct View<'a, W: World> {
    o: &'a Overlay,
    pub inner: W,
}

impl<W: World> World for View<'_, W> {
    #[inline]
    fn state(&mut self, x: i32, y: i32, z: i32) -> Option<u32> {
        let base = self.inner.state(x, y, z);
        if self.o.cells.is_empty() || base.is_none() {
            return base;
        }
        self.o.get(x, y, z).or(base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The primary of a column can be many ticks behind (a long search holds its packets): a bot that clicked goes by the server's answer on its
    /// own connection, and does not click the cell again because the shared store still shows air.
    #[test]
    fn the_servers_answer_holds_until_the_store_shows_it() {
        let c = [1, 2, 3];
        let mut o = Overlay::default();
        o.predict_held(c, 7);
        assert_eq!(o.held(1, 2, 3), Some((7, false)));
        o.answer(c, 9);
        assert_eq!(
            (o.held(1, 2, 3), o.answered()),
            (Some((9, true)), vec![(c, 9)])
        );
        o.server_cell(c);
        assert!(o.is_empty() && o.answered().is_empty());
        // any other prediction is gone with the answer
        o.predict(c, 7);
        o.answer(c, 9);
        assert_eq!(o.get(1, 2, 3), None);
    }
}
