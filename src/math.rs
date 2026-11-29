#[cfg(feature = "experiment-n_gram-skips")]
const GEOMETRIC_RATIO: f64 = 1.35;

use crate::tokens::ChainsSize;

#[cfg(feature = "experiment-n_gram-skips")]
use crate::{CHAINS_START, CTX_LEN};

pub fn build_active_orders() -> Vec<ChainsSize> {
    #[cfg(not(feature = "experiment-n_gram-skips"))]
    {
        (crate::CHAINS_START..=crate::CTX_LEN).collect()
    }

    #[cfg(feature = "experiment-n_gram-skips")]
    {
        if crate::CTX_LEN == 0 {
            return if CHAINS_START == 0 { vec![0] } else { Vec::new() };
        }

        let mut orders: Vec<ChainsSize> = Vec::new();
        let mut cur: ChainsSize = CTX_LEN;

        loop {
            orders.push(cur);
            if cur <= 1 {
                break;
            }
            let next = ((cur as f64) / GEOMETRIC_RATIO).round() as ChainsSize;
            cur = next.min(cur - 1).max(1);
        }

        if CHAINS_START == 0 {
            orders.push(0);
        }

        orders.reverse();
        orders
    }
}

/* Statistics for each sample */
// struct SampleStats {
//     pub bytes_counts: [[usize; 256]; crate::CTX_LEN + 1],
// }

// impl SampleStats {
//     pub fn new() -> Self {
//         SampleStats {
//             bytes_counts: [[0; 256]; crate::CTX_LEN + 1],
//         }
//     }
// }
