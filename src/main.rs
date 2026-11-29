mod io;
mod math;
mod memory;
mod text;
mod tokens;
mod wordbag;

use rayon::iter::{IntoParallelRefMutIterator, ParallelIterator};
use zzz::ProgressBarIterExt as _;

const CTX_LEN: tokens::ChainsSize = 24;
const SAMPLE_SEQ: usize = 10000;
const PREFILL_CT: u8 = 0;
const NUM_SAMPLES: usize = 10;
const BACKOFF_ALPHA: f64 = 0.35;

#[cfg(feature = "chain_zero")]
const CHAINS_START: tokens::ChainsSize = 0;

#[cfg(not(feature = "chain_zero"))]
const CHAINS_START: tokens::ChainsSize = 1;

fn train_chain_ngram(
    chain: &mut tokens::TokenChain,
    bag: &wordbag::WordBag,
    n_gram: tokens::ChainsSize,
    next_tokens: [tokens::TokenId; u8::MAX as usize + 1],
    file_reader: &memmap2::Mmap,
    file_weight: u64,
) {
    let mut window_iterator = io::sliding_window_reader(file_reader, (n_gram + 1).into());
    let mut dist: &mut tokens::TokenDist;
    let mut window: &[u8] = &[];

    let token_start = bag.get_id(tokens::SpecialToken::Start).unwrap();
    let token_zero_gram = bag.get_id(tokens::SpecialToken::ZeroGram).unwrap();
    let token_end = bag.get_id(tokens::SpecialToken::End).unwrap();
    
    let order_bag: Option<&wordbag::OrderBag> = bag.get_bag(n_gram);
    
    // First window is special
    if n_gram != 0 {
        let order_bag = order_bag.unwrap();
        if let Some(i_window) = window_iterator.next() {
            window = i_window;

            let mut p_window = i_window.to_vec();

            // Token Start
            if let Some(&first) = p_window.first() {
                #[cfg(not(feature = "constrained_sampler"))]
                let utf8check: bool = true;
                #[cfg(feature = "constrained_sampler")]
                let utf8check: bool = text::is_valid_next_utf8_byte(first, &[]);

                if utf8check {
                    // Using the weight for the start ones seem to generally produce poor resoults...
                    // TODO: Put a feature flag on this
                    // chain.entry(token_start).or_default().increment_weighted(next_tokens[first as usize], file_weight);
                    chain.entry(token_start).or_default().increment(next_tokens[first as usize]);
                }
            }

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
                        let prefix_t_t: tokens::TokenId;
                        if prefix_t.iter().all(|&x| x == 0) {
                            prefix_t_t = token_zero_gram;
                        } else {
                            prefix_t_t = order_bag.get_id(prefix_t).unwrap();
                        }
                        dist = chain.entry(prefix_t_t).or_default();
                        // Using the weight for the start ones seem to generally produce poor resoults...
                        // TODO: Put a feature flag on this
                        // dist.increment_weighted(next_tokens[next_t as usize], file_weight);
                        dist.increment(next_tokens[next_t as usize]);
                    }
                }
            }

            // Normal window proc
            if let Some((&next_t, prefix_t)) = window.split_last() {
                #[cfg(not(feature = "constrained_sampler"))]
                let utf8check: bool = true;
                #[cfg(feature = "constrained_sampler")]
                let utf8check: bool = prefix_t.len() < 4 || text::is_valid_next_utf8_byte(next_t, prefix_t);
                if utf8check {
                    dist = chain.entry(order_bag.get_id(prefix_t).unwrap()).or_default();
                    dist.increment_weighted(next_tokens[next_t as usize], file_weight);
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
            let utf8check: bool = prefix_t.len() < 4 || text::is_valid_next_utf8_byte(next_t, prefix_t);
            if utf8check {
                window = i_window;
                let prefix_key = if n_gram != 0 { order_bag.unwrap().get_id(prefix_t).unwrap() } else { token_zero_gram };
                dist = chain.entry(prefix_key).or_default();
                dist.increment_weighted(next_tokens[next_t as usize], file_weight);
            }
        }
    }

    // Last window is also special
    if n_gram != 0 && window.len() > 0 {
        let order_bag = order_bag.unwrap();
        dist = chain.entry(order_bag.get_id(&window[1..]).unwrap()).or_default();
        dist.increment_weighted(token_end, file_weight);
    }
}

fn train_chains_from_files(bag: &wordbag::WordBag, chains: &mut tokens::TokenChains, sources: &Vec<io::Source>) {
    let next_tokens: [tokens::TokenId; u8::MAX as usize + 1] = std::array::from_fn(|i| bag.get_id(tokens::TokenValue::Next(i as u8)).unwrap());
    let train_ngrams: Vec<tokens::ChainsSize> = math::build_active_orders();

    println!("train_chains_from_files:");
    for source in sources {
        for file in source.get_file_readers() {
            let chains_iter = chains.par_iter_mut().filter(|(chain_id, _)| {
                let n_gram = chain_id.0;

                let chain_range = file.chain_range.contains(&n_gram);
                let chain_train = train_ngrams.contains(&n_gram);
                let file_len = file.mmap.len() >= (n_gram + 1).into();

                chain_range && chain_train && file_len
            });

            chains_iter.for_each(|(chain_id, chain)| {
                train_chain_ngram(chain, bag, chain_id.0, next_tokens, &file.mmap, file.weight);
            });
        }
    }
}

pub fn select_dist<'a>(
    dists: &[&'a tokens::TokenDist],
    zero_gram: &'a tokens::TokenDist,
    allowed: &[tokens::TokenId],
    alpha: f64,
    rng: &mut rand::rngs::SmallRng,
) -> &'a tokens::TokenDist {
    for &dist in dists {
        let (total, types) = dist.constrained_stats(allowed);
        if total == 0 {
            continue;
        }

        let backoff_mass = alpha * (types as f64);
        let p_backoff = backoff_mass / (total as f64 + backoff_mass);
        if rand::RngExt::random_range(rng, 0.0..1.0) >= p_backoff {
            return dist;
        }
    }

    zero_gram
}

fn sample_chains_backoff(bag: &wordbag::WordBag, chains: &tokens::TokenChains, backoff_alpha: f64) {
    let mut rng: rand::rngs::SmallRng = rand::make_rng();
    let mut prefix_t: [u8; CTX_LEN as usize] = [PREFILL_CT; CTX_LEN as usize];
    let mut output: Vec<u8> = Vec::with_capacity(SAMPLE_SEQ);

    let next_tokens: [tokens::TokenId; u8::MAX as usize + 1] = std::array::from_fn(|i| bag.get_id(tokens::TokenValue::Next(i as u8)).unwrap());
    let token_zero_gram = bag.get_id(tokens::SpecialToken::ZeroGram).unwrap();
    let token_start = bag.get_id(tokens::SpecialToken::Start).unwrap();
    let token_end = bag.get_id(tokens::SpecialToken::End).unwrap();
    let mut n_gram_iter = math::build_active_orders();
    n_gram_iter.reverse();

    println!("sample_chains:");
    'sample: for _ in (0..SAMPLE_SEQ).progress() {
        let mut allowed_next_ts: Vec<tokens::TokenId> =
            text::valid_next_utf8_bytes(&prefix_t).iter().cloned().flatten().map(|x| next_tokens[x as usize]).collect();
        allowed_next_ts.push(token_end);

        let dists: Vec<&tokens::TokenDist> = n_gram_iter
            .iter()
            .filter_map(|&n_gram| {
                let this_prefix_t: tokens::TokenId;
                if n_gram == 0 {
                    this_prefix_t = token_zero_gram;
                } else if prefix_t.iter().all(|&x| x == PREFILL_CT) {
                    this_prefix_t = token_start;
                } else {
                    match bag.get_id(prefix_t.get(((CTX_LEN - n_gram) as usize)..).unwrap()) {
                        Some(id) => this_prefix_t = id,
                        None => return None,
                    }
                };
                return chains.get(&tokens::ChainId(n_gram)).unwrap().get(&this_prefix_t);
            })
            .collect();

        #[cfg(not(feature = "chain_zero"))]
        let zero_gram_dist: &tokens::TokenDist = &tokens::TokenDist::flat(&allowed_next_ts);

        #[cfg(feature = "chain_zero")]
        let zero_gram_dist: &tokens::TokenDist = chains.get(&tokens::ChainId(0)).unwrap().get(&token_zero_gram).unwrap();

        let dist: &tokens::TokenDist = select_dist(&dists, zero_gram_dist, &allowed_next_ts, backoff_alpha, &mut rng);

        let sample: tokens::TokenId = if cfg!(feature = "constrained_sampler") {
            dist.sample_constrained(&mut rng, &allowed_next_ts).unwrap()
        } else {
            dist.sample_basic(&mut rng).unwrap()
        };

        match bag.i2s(sample) {
            Some(next_s) => {
                match next_s {
                    tokens::TokenValue::Next(next) => {
                        output.push(next);
                        // The order and function are fucking correct, don't touch it
                        prefix_t[0] = next;
                        prefix_t.rotate_left(1);
                    }
                    tokens::TokenValue::Special(special_t) => match special_t {
                        tokens::SpecialToken::End => break 'sample,
                        tokens::SpecialToken::Start => unreachable!(),
                        tokens::SpecialToken::ZeroGram => unreachable!(),
                        tokens::SpecialToken::WordListStart => unreachable!(),
                    },
                    tokens::TokenValue::Normal(_) => unreachable!(),
                }
            }
            None => {
                println!("Fuck.");
                dbg!(sample);
                dbg!(prefix_t);
                dbg!(text::decode_chopped_utf8(&prefix_t));
                panic!("WOOPS: We shouldn't have got here!!! #2")
            }
        };
    }

    println!();
    println!("SAMPLED:\n---\n\n{:}\n\n----\n", text::decode_chopped_utf8(&output));
    // println!("SAMPLED RAW:\t\t{:?}", &output);
    println!("PREFIX BUFFER STATE: {:?}", &prefix_t);
    println!("PREFIX BUFFER STATE (READABLE): {:?}", text::decode_chopped_utf8(&prefix_t));
    println!();
}

fn main() {
    println!(
        "With config:\n\tCTX_LEN = {:}\n\tSAMPLE_SEQ = {:}\n\tPREFILL_CT = {:}\n\tNUM_SAMPLES = {:}\n\tBACKOFF_ALPHA = {:}\n",
        CTX_LEN, SAMPLE_SEQ, PREFILL_CT, NUM_SAMPLES, BACKOFF_ALPHA
    );

    let test_files: Vec<io::Source> = vec![
        io::Source::from_glob(0001^0, CHAINS_START..=(CTX_LEN - 20), r"src/*.rs"),
    ];

    // init
    let mut chains: tokens::TokenChains = tokens::TokenChains::new();

    println!("Building bag+chains for n-grams: {:?}", math::build_active_orders());

    #[cfg(feature = "chain_zero")]
    chains.insert(tokens::ChainId(0), std::collections::HashMap::with_capacity_and_hasher(1, ahash::RandomState::new()));

    chains.insert(tokens::ChainId(1), std::collections::HashMap::with_capacity_and_hasher(u8::MAX as usize, ahash::RandomState::new()));

    for n_gram in math::build_active_orders() {
        chains.entry(tokens::ChainId(n_gram)).or_insert_with(|| std::collections::HashMap::with_hasher(ahash::RandomState::new()));
    }

    let mut bag = wordbag::WordBag::new();
    bag.train_from_files(&test_files);

    let bag_size: usize;
    let chains_size: usize;

    {
        bag_size = memory::size_of_wordbag(&bag);
        println!("\nBAG MEMORY USAGE:");
        println!("WordBag: {:>12} bytes ({})", bag_size, memory::format_bytes(bag_size));
        println!("\nPER-ORDER BAG MEMORY USAGE:");
        let mut orders: Vec<&wordbag::OrderBag> = bag.orders().iter().collect();
        orders.sort_by_key(|ob| ob.order());
        for order_bag in orders {
            let order_size = memory::size_of_order_bag(order_bag);
            println!(
                "Order({:>3}): {:>10} tokens, {:>12} bytes ({})",
                order_bag.order(),
                order_bag.len(),
                order_size,
                memory::format_bytes(order_size)
            );
        }
        println!();
    }

    train_chains_from_files(&bag, &mut chains, &test_files);

    {
        // memory usage stuff
        chains_size = memory::size_of_token_chains(&chains);

        let total_size = bag_size + chains_size;
        println!("\nCHAIN MEMORY USAGE:");
        println!("TokenChains: {:>12} bytes ({})\n", chains_size, memory::format_bytes(chains_size));
        println!("\nPER-CHAIN MEMORY USAGE:");
        for (chain_id, chain) in &chains {
            let chain_size = memory::size_of_token_chain(chain);
            println!("Chain({:>3}): {:>10} keys, {:>12} bytes ({})", chain_id.0, chain.len(), chain_size, memory::format_bytes(chain_size));
        }

        println!("\nTotal Memory Usage (Bag + Chain): {:>12} bytes ({})\n", total_size, memory::format_bytes(total_size));
    }

    for _ in 0..NUM_SAMPLES {
        println!("\n\nSAMPLE WITH BACKOFF_ALPHA = {:}\n", BACKOFF_ALPHA);
        sample_chains_backoff(&bag, &chains, BACKOFF_ALPHA);
        // println!("SAMPLE WITH BACKOFF_ALPHA = {:}", BACKOFF_ALPHA * 2.0);
        // sample_chains_backoff(&bag, &chains, BACKOFF_ALPHA * 2.0);
        // println!("SAMPLE WITH BACKOFF_ALPHA = {:}", BACKOFF_ALPHA * 10.0);
        // sample_chains_backoff(&bag, &chains, BACKOFF_ALPHA * 10.0);
    }
}
