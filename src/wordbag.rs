use std::hash::{BuildHasher, Hash, Hasher};

use ahash::RandomState;
use hashbrown::HashTable;
use hashbrown::hash_table::Entry;
use indexmap::Equivalent;

use crate::PREFILL_CT;
use crate::io;
use crate::math;
use crate::text;

use crate::tokens::{ChainsSize, SpecialToken, TokenId, TokenSize, TokenValue};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenRef<'a> {
    Special(SpecialToken),
    Normal(&'a [u8]),
    Next(u8),
}

impl Hash for TokenRef<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            TokenRef::Special(special) => {
                0u8.hash(state);
                special.hash(state);
            }
            TokenRef::Normal(bytes) => {
                1u8.hash(state);
                bytes.hash(state);
            }
            TokenRef::Next(byte) => {
                2u8.hash(state);
                byte.hash(state);
            }
        }
    }
}

impl Equivalent<TokenValue> for TokenRef<'_> {
    fn equivalent(&self, key: &TokenValue) -> bool {
        match (self, key) {
            (TokenRef::Special(a), TokenValue::Special(b)) => a == b,
            (TokenRef::Normal(a), TokenValue::Normal(b)) => *a == b.as_slice(),
            (TokenRef::Next(a), TokenValue::Next(b)) => a == b,
            _ => false,
        }
    }
}

pub trait TokenInput {
    fn as_token_ref(&self) -> TokenRef<'_>;
    // fn into_token_value(self) -> TokenValue;
}

impl TokenInput for TokenValue {
    fn as_token_ref(&self) -> TokenRef<'_> {
        match self {
            TokenValue::Special(special) => TokenRef::Special(*special),
            TokenValue::Normal(bytes) => TokenRef::Normal(bytes.as_slice()),
            TokenValue::Next(byte) => TokenRef::Next(*byte),
        }
    }

    // fn into_token_value(self) -> TokenValue {
    //     self
    // }
}

impl TokenInput for &TokenValue {
    fn as_token_ref(&self) -> TokenRef<'_> {
        <TokenValue as TokenInput>::as_token_ref(*self)
    }

    // fn into_token_value(self) -> TokenValue {
    //     TokenValue::clone(self)
    // }
}

impl TokenInput for SpecialToken {
    fn as_token_ref(&self) -> TokenRef<'_> {
        TokenRef::Special(*self)
    }

    // fn into_token_value(self) -> TokenValue {
    //     TokenValue::Special(self)
    // }
}

impl TokenInput for &[u8] {
    fn as_token_ref(&self) -> TokenRef<'_> {
        TokenRef::Normal(*self)
    }

    // fn into_token_value(self) -> TokenValue {
    //     TokenValue::Normal(self.to_vec())
    // }
}

impl TokenInput for &u8 {
    fn as_token_ref(&self) -> TokenRef<'_> {
        TokenRef::Next(**self)
    }

    // fn into_token_value(self) -> TokenValue {
    //     TokenValue::Next(*self)
    // }
}

impl<const N: usize> TokenInput for &[u8; N] {
    fn as_token_ref(&self) -> TokenRef<'_> {
        TokenRef::Normal(self.as_slice())
    }

    // fn into_token_value(self) -> TokenValue {
    //     TokenValue::Normal(self.to_vec())
    // }
}

impl TokenInput for TokenRef<'_> {
    fn as_token_ref(&self) -> TokenRef<'_> {
        *self
    }

    // fn into_token_value(self) -> TokenValue {
    //     match self {
    //         TokenRef::Special(special) => TokenValue::Special(special),
    //         TokenRef::Normal(bytes) => TokenValue::Normal(bytes.to_vec()),
    //         TokenRef::Next(byte) => TokenValue::Next(byte),
    //     }
    // }
}

#[inline]
fn hash_bytes<S: BuildHasher>(build_hasher: &S, bytes: &[u8]) -> u64 {
    let mut state = build_hasher.build_hasher();
    state.write(bytes);
    state.finish()
}

#[derive(Debug, Clone)]
pub struct OrderBag {
    order: ChainsSize,
    arena: Vec<u8>,
    table: HashTable<TokenSize>,
    hasher: RandomState,
}

impl OrderBag {
    pub fn with_capacity_and_hasher(order: ChainsSize, capacity: usize, hasher: RandomState) -> Self {
        assert!(order > 0);
        Self { order, arena: Vec::with_capacity(capacity * (order as usize)), table: HashTable::with_capacity(capacity), hasher }
    }

    #[inline]
    fn slice_at(arena: &[u8], order: ChainsSize, id: TokenSize) -> &[u8] {
        let stride = order as usize;
        let start = (id as usize) * stride;
        &arena[start..start + stride]
    }

    pub fn i2s(&self, token: TokenId) -> Option<&[u8]> {
        if token.chain != self.order {
            return None;
        }
        let stride = self.order as usize;
        let start = usize::try_from(token.id).ok()?.checked_mul(stride)?;
        let end = start.checked_add(stride)?;
        self.arena.get(start..end)
    }

    pub fn get_id(&self, token: &[u8]) -> Option<TokenId> {
        debug_assert_eq!(token.len(), self.order as usize);

        let hash = hash_bytes(&self.hasher, token);
        let order = self.order;
        let arena = &self.arena;

        self.table.find(hash, |&id| Self::slice_at(arena, order, id) == token).map(|&id| TokenId { chain: order, id })
    }

    pub fn s2i(&mut self, token: &[u8]) -> TokenId {
        debug_assert_eq!(token.len(), self.order as usize);

        let hash = hash_bytes(&self.hasher, token);
        let order = self.order;
        let arena = &self.arena;
        let hasher = &self.hasher;

        let entry = self.table.entry(hash, |&id| Self::slice_at(arena, order, id) == token, |&id| hash_bytes(hasher, Self::slice_at(arena, order, id)));

        match entry {
            Entry::Occupied(occupied) => TokenId { chain: order, id: *occupied.get() },
            Entry::Vacant(vacant) => {
                let id = (self.arena.len() / (order as usize)) as TokenSize;
                self.arena.extend_from_slice(token);
                vacant.insert(id);
                TokenId { chain: order, id }
            }
        }
    }

    pub fn shrink_to_fit(&mut self) {
        self.arena.shrink_to_fit();

        let order = self.order;
        let arena = &self.arena;
        let hasher = &self.hasher;

        self.table.shrink_to_fit(|&id| hash_bytes(hasher, Self::slice_at(arena, order, id)));
    }
}

#[derive(Debug, Clone)]
pub struct WordBag {
    orders: Vec<OrderBag>,
}

impl Default for WordBag {
    fn default() -> Self {
        Self::new()
    }
}

impl WordBag {
    pub fn new() -> Self {
        Self { orders: Vec::new() }
    }
}

impl WordBag {
    pub fn get_or_create_order(&mut self, order: ChainsSize) -> &mut OrderBag {
        if let Some(order_idx) = self.orders.iter().position(|x| x.order == order) {
            return &mut self.orders[order_idx];
        } else {
            self.orders.push(OrderBag::with_capacity_and_hasher(order, 0, RandomState::new()));
            return self.orders.last_mut().unwrap();
        }
    }

    pub fn i2s(&self, p_token: TokenId) -> Option<TokenValue> {
        if p_token.chain == 0 {
            if p_token.id > u8::MAX as TokenSize {
                Some(TokenValue::Special(SpecialToken::try_from(p_token.id).unwrap()))
            } else {
                Some(TokenValue::Next(p_token.id as u8))
            }
        } else {
            if let Some(order_idx) = self.orders.iter().position(|x| x.order == p_token.chain) {
                Some(TokenValue::Normal(self.orders[order_idx].i2s(p_token).unwrap().to_vec()))
            } else {
                None
            }
        }
    }

    pub fn get_id<T: TokenInput>(&self, s_token: T) -> Option<TokenId> {
        match s_token.as_token_ref() {
            TokenRef::Special(special) => {
                let code = special as TokenSize;
                if code <= u8::MAX as TokenSize { Some(TokenId { chain: 0, id: code }) } else { None }
            }
            TokenRef::Next(byte) => Some(TokenId { chain: 0, id: byte as TokenSize }),
            TokenRef::Normal(bytes) => {
                let order = bytes.len() as ChainsSize;
                self.orders
                    .iter()
                    .find(|order_bag| order_bag.order == order)
                    .and_then(|order_bag| order_bag.get_id(bytes))
            }
        }
    }

    // pub fn tokens_iter(&self) -> impl Iterator<Item = &TokenValue> {
    //     self.tokens.iter()
    // }

    // pub fn tokens_capacity(&self) -> usize {
    //     self.tokens.capacity()
    // }

    // pub fn tokens_len(&self) -> usize {
    //     self.tokens.len()
    // }

    pub fn s2i<T: TokenInput>(&mut self, s_token: T) -> TokenId {
        let s_token = s_token.as_token_ref();

        if let Some(id) = self.get_id(s_token) {
            return id;
        } else {
            match s_token {
                TokenRef::Special(special) => {
                    let code = special as TokenSize;
                    if code <= u8::MAX as TokenSize {
                        return TokenId { chain: 0, id: code };
                    } else {
                        panic!("Invalid special token code");
                    }
                }
                TokenRef::Next(byte) => {
                    return TokenId { chain: 0, id: byte as TokenSize };
                }
                TokenRef::Normal(bytes) => {
                    let order = bytes.len() as ChainsSize;
                    let order_bag = self.get_or_create_order(order);
                    let id = order_bag.s2i(bytes);
                    return id;
                }
            }
        }
    }

    // pub fn keys(&self) -> impl ExactSizeIterator<Item = TokenId> {
    //     (0..self.tokens.len()).map(|idx| TokenId(idx as TokenSize))
    // }

    // pub fn values(&self) -> impl ExactSizeIterator<Item = &TokenValue> {
    //     self.tokens.iter()
    // }

    pub fn train_from_files(&mut self, sources: &Vec<io::Source>) {
        println!("train_wordbag_from_files:");

        let n_gram_iter = math::build_active_orders();

        for files in sources {
            for file in files.get_file_readers() {
                'n_gram_iter: for &n_gram in n_gram_iter.iter() {
                    if file.mmap.len() < (n_gram + 1).into() || !file.chain_range.contains(&n_gram) || n_gram == 0 {
                        continue 'n_gram_iter;
                    };

                    let mut window_iterator = io::sliding_window_reader(&file.mmap, (n_gram + 1).into());
                    let mut window: &[u8] = &[];

                    // First window is special
                    if n_gram != 0 {
                        if let Some(i_window) = window_iterator.next() {
                            window = i_window;

                            let mut p_window = i_window.to_vec();

                            // No, Jimmy, I don't care about files that start with 0x00 either
                            for _ in 1..n_gram {
                                // Splowly replace the window with
                                // prefill from left to right
                                // pushint the right out of frame
                                p_window.rotate_right(1);
                                p_window[0] = PREFILL_CT;

                                if let Some((&next_t, prefix_t)) = p_window.split_last() {
                                    #[cfg(not(feature = "constrained_sampler"))]
                                    let utf8check: bool = true;
                                    #[cfg(feature = "constrained_sampler")]
                                    let utf8check: bool = text::is_valid_next_utf8_byte(next_t, prefix_t);

                                    if !prefix_t.iter().all(|&x| x == PREFILL_CT) && utf8check {
                                        self.s2i(prefix_t);
                                    }
                                }
                            }

                            // Normal window proc
                            if let Some((&next_t, prefix_t)) = window.split_last() {
                                #[cfg(not(feature = "constrained_sampler"))]
                                let utf8check: bool = true;
                                #[cfg(feature = "constrained_sampler")]
                                let utf8check: bool = prefix_t.len() >= 4 || text::is_valid_next_utf8_byte(next_t, prefix_t);
                                if utf8check {
                                    self.s2i(prefix_t);
                                }
                            }
                        }
                    }

                    // Rest of the windows
                    for i_window in window_iterator {
                        if let Some((&next_t, prefix_t)) = i_window.split_last() {
                            #[cfg(not(feature = "constrained_sampler"))]
                            let utf8check: bool = true;
                            #[cfg(feature = "constrained_sampler")]
                            let utf8check: bool = prefix_t.len() >= 4 || text::is_valid_next_utf8_byte(next_t, prefix_t);
                            if utf8check {
                                window = i_window;
                                self.s2i(prefix_t);
                            };
                        }
                    }

                    // Last window is also special
                    if window.len() > 0 {
                        self.s2i(&window[1..]);
                    }
                }
            }
        }

        self.shrink_to_fit();
    }

    fn shrink_to_fit(&mut self) {
        for order_bag in self.orders.iter_mut() {
            order_bag.shrink_to_fit();
        }
    }
}
