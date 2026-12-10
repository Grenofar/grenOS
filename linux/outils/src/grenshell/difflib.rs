//! `difflib.get_close_matches` de Python, à l'identique : les mêmes
//! « tu voulais dire » que l'ancien GrenShell (Ratcliff/Obershelp, sans les
//! « déchets » automatiques, qui ne jouent qu'au-delà de 200 signes).

/// Le plus long bloc commun de a[alo..ahi] et b[blo..bhi] : le premier dans
/// a, puis le premier dans b, comme find_longest_match.
fn plus_long(a: &[char], b: &[char], alo: usize, ahi: usize, blo: usize, bhi: usize) -> (usize, usize, usize) {
    let (mut mi, mut mj, mut mk) = (alo, blo, 0);
    let mut longueurs: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    for i in alo..ahi {
        let mut nouvelles = std::collections::HashMap::new();
        for j in blo..bhi {
            if a[i] != b[j] {
                continue;
            }
            let k = longueurs.get(&(j.wrapping_sub(1))).copied().filter(|_| j > 0).unwrap_or(0) + 1;
            nouvelles.insert(j, k);
            if k > mk {
                mi = i + 1 - k;
                mj = j + 1 - k;
                mk = k;
            }
        }
        longueurs = nouvelles;
    }
    (mi, mj, mk)
}

fn correspondances(a: &[char], b: &[char], alo: usize, ahi: usize, blo: usize, bhi: usize) -> usize {
    let (i, j, k) = plus_long(a, b, alo, ahi, blo, bhi);
    if k == 0 {
        return 0;
    }
    k + correspondances(a, b, alo, i, blo, j) + correspondances(a, b, i + k, ahi, j + k, bhi)
}

/// 2·M / T, comme SequenceMatcher(None, a, b).ratio().
pub fn ratio(a: &str, b: &str) -> f64 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let t = a.len() + b.len();
    if t == 0 {
        return 1.0;
    }
    2.0 * correspondances(&a, &b, 0, a.len(), 0, b.len()) as f64 / t as f64
}

/// Les `n` meilleures possibilités au-dessus de `cutoff`, de la meilleure à
/// la moins bonne ; à égalité, celle qui vient la dernière dans l'ordre
/// alphabétique d'abord (heapq.nlargest sur (score, mot)).
pub fn proches(mot: &str, possibilites: &[String], n: usize, cutoff: f64) -> Vec<String> {
    let mut res: Vec<(f64, &String)> = possibilites.iter().filter_map(|x| {
        let r = ratio(x, mot);
        (r >= cutoff).then_some((r, x))
    }).collect();
    res.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then(b.1.cmp(a.1)));
    res.into_iter().take(n).map(|(_, x)| x.clone()).collect()
}

#[cfg(test)]
mod essais {
    #[test]
    fn comme_python() {
        // Valeurs relevées avec difflib.SequenceMatcher de Python 3.13.
        assert!((super::ratio("creeer", "creer") - 0.9090909090909091).abs() < 1e-12);
        assert!((super::ratio("pyton", "python") - 0.9090909090909091).abs() < 1e-12);
        assert_eq!(super::ratio("abc", "xyz"), 0.0);
        let p: Vec<String> = ["citer", "creer", "create", "copier"].iter().map(|s| s.to_string()).collect();
        assert_eq!(super::proches("creeer", &p, 1, 0.6), ["creer"]);
    }
}
