// 入口の検査。DNS リバインディング対策の Host の検証と、閲覧専用を守るメソッドの制限。どちらも、道を調べる前に通す。
// crate は、このクレート（paint-web）の一番上。crate::http は、同じクレートの http.rs。
use crate::http::{Request, Response};

// 通すメソッド。これ以外（POST・PUT・DELETE・PATCH・OPTIONS など）は 405。
// [&str; 2] は、借りた文字が 2 つの配列の型。
const ALLOWED_METHODS: [&str; 2] = ["GET", "HEAD"];

// 許可する Host の一覧（小文字にそろえて持つ）。
// フィールドに pub が無いので、外からは直接作れない（new を通す）。
pub struct Guard {
    allowed: Vec<String>,
}

// Guard のメソッドを足す。
impl Guard {
    // port は、待ち受けているポート。127.0.0.1:port と localhost:port に、--allow-host の名前を足す。
    #[must_use]
    // u16 はポート番号の型。&[String] は、String の並びを借りたもの（スライス）。
    pub fn new(port: u16, allow_hosts: &[String]) -> Self {
        // vec![...] は、値を並べて Vec を作るマクロ。format!("...{port}") は、変数 port を文字に入れる。
        let mut allowed = vec![format!("127.0.0.1:{port}"), format!("localhost:{port}")];
        // extend は、並びの後ろに、別の並びの値を足していく。iter().map(...) で 1 つずつ小文字にした文字を作る。
        allowed.extend(allow_hosts.iter().map(|host| host.to_ascii_lowercase()));

        // フィールドと同じ名前の変数は、名前だけで書ける（allowed: allowed の省略）。
        Self { allowed }
    }

    // 通さないときは、その返事を返す。順番は Host → Origin → メソッド（許可されていないものには、後ろの検査の結果も教えない）。
    #[must_use]
    // &self は、自分を借りる（読むだけ）。Option<Response> は、断るなら Some(返事)、通すなら None。
    pub fn check(&self, request: &Request) -> Option<Response> {
        // ! は否定。self.メソッド(...) は、同じ型の別のメソッドを呼ぶ。
        if !self.host_allowed(request) {
            // return は、関数をここで終える。Some(...) で包んで「断る」を返す。
            return Some(Response::error(
                403,
                "forbidden_host",
                "この Host では使えません（--allow-host で許可してください）",
            ));
        }
        // contains は、並びの中に同じ値があるか。as_str() は、String を &str として借りる。&request.method.as_str() の & は、contains が借りた値を欲しがるため。
        // Host の次に Origin を調べる。ブラウザは、別のサイトのページから送るリクエストに Origin（送り元のサイト）を付ける。EventSource や fetch でこのサーバーを呼ばれても、許可リストに無い送り元なら 403 にする。
        if !self.origin_allowed(request) {
            return Some(Response::error(
                403,
                "forbidden_origin",
                "他のサイトからは使えません（Origin が許可されていません）",
            ));
        }
        if ALLOWED_METHODS.contains(&request.method.as_str()) {
            return None;
        }

        // let mut は、あとで中身を変える変数。405 の返事に、Allow の見出しを足すために変える。
        let mut response = Response::error(
            405,
            "method_not_allowed",
            "閲覧専用です（GET と HEAD だけ使えます）",
        );
        // push は、並びの最後に 1 つ足す。("Allow", "GET, HEAD") は、2 つの文字の組（タプル）。
        response.extra.push(("Allow", "GET, HEAD"));
        // 最後の式。; が無いので、これが戻り値になる。
        Some(response)
    }

    // 他のサイトのページからのリクエスト（ブラウザが Origin か Sec-Fetch-Site で知らせる）を断る。Origin が無く Sec-Fetch-Site も無い（curl など）か、同じ出所（same-origin）か、アドレスバーからの直接の移動（none）は通す。
    // Origin があれば、Host と同じ許可リストに合うこと（null は合わない）。same-site は、Origin が合うときだけ。cross-site と、知らない値は断る。見出しが重なっているときも断る。
    // match request.origins.as_slice() は、並びの形で分ける。[] は 0 個、[origin] はちょうど 1 個、_ は 2 個以上。return false は、match の腕の中から関数を抜ける。Option<bool> の None は「Origin が無い」、Some(true / false) は「合う / 合わない」。
    fn origin_allowed(&self, request: &Request) -> bool {
        let origin_ok = match request.origins.as_slice() {
            [] => None,
            [origin] => Some(self.origin_matches(origin)),
            _ => return false,
        };

        // 同じ並びのパターンを、Sec-Fetch-Site にも使う。入れ子の match で、値の文字（as_str）ごとに分ける。
        match request.fetch_sites.as_slice() {
            // unwrap_or(true) は、None（Origin が無い）なら true。Some のときは中の値（合うかどうか）。
            [] => origin_ok.unwrap_or(true),
            [site] => match site.as_str() {
                // | は「どれかに当てはまれば」。same-origin は同じ出所、none はアドレスバーなどからの直接の移動。
                "same-origin" | "none" => origin_ok.unwrap_or(true),
                // same-site は、同じ登録ドメインの別のオリジン（例: localhost の別のポート）。Origin が合うときだけ通す。Option どうしも == で比べられる。
                "same-site" => origin_ok == Some(true),
                _ => false,
            },
            _ => false,
        }
    }

    // Origin は「http か https」+ :// + 許可リストのどれか（道や末尾の / があれば合わない）。
    // to_ascii_lowercase() で小文字にして比べる。strip_prefix("http://") は、先頭が合えば残りを Some で返す。or_else(|| ...) は、None のときだけ次の案（https://）を試す。
    fn origin_matches(&self, origin: &str) -> bool {
        let lower = origin.to_ascii_lowercase();
        let authority = lower
            .strip_prefix("http://")
            .or_else(|| lower.strip_prefix("https://"));

        // is_some_and(|x| 条件) は、Some のときだけ条件を調べる（None なら false）。any(|host| host == authority) は、許可リストのどれかと同じか。道や末尾の / が付いていると、同じにならない。
        authority.is_some_and(|authority| self.allowed.iter().any(|host| host == authority))
    }

    // Host は、ちょうど 1 つで、一覧のどれかと（大文字小文字を区別せず）同じときだけ通す。
    // pub が無いので、このファイルの中だけで使える。bool を返す。
    fn host_allowed(&self, request: &Request) -> bool {
        // as_slice() は、Vec を借りた範囲（スライス）にする。[host] は、「ちょうど 1 つの並び」の形で、その 1 つを host という名前で取り出す。0 個や 2 個以上なら、else に進んで false を返す（Host の見出しがちょうど 1 つでなければ通さない）。
        let [host] = request.hosts.as_slice() else {
            return false;
        };

        // to_ascii_lowercase() は、英字を小文字にした新しい文字を作る。大文字小文字を区別せずに比べるため。
        self.allowed.contains(&host.to_ascii_lowercase())
    }
}

/// --allow-host の値を確かめて、小文字にした形（ホスト名、またはホスト名:ポート）で返す。ホスト名は、`.` で区切った 1〜63 文字の部分（英数字と `-`。`-` で始まらず終わらない）で、全体は 253 文字まで。ポートは 1〜65535 の数字だけ（先頭の 0 は外す）。
/// # Errors
/// 空・使えない文字・形のおかしいホスト名・範囲の外のポートのとき。
// /// の説明の下に足した説明。Result<String, String> は、成功なら整えた文字、失敗ならエラーの文。match の結果を、(ホスト名, ポートの文字 or 無し) の組にして受け取る。
pub fn parse_allow_host(text: &str) -> Result<String, String> {
    let (name, port) = match text.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (text, None),
    };
    // Option<&str> の map(parse_port) は、Some のときだけポートを読む（結果は Option<Result<u16, String>>）。transpose() は、Option<Result<..>> を Result<Option<..>, ..> に入れ替える（ポートが無い場合は Ok(None)）。
    let port = port.map(parse_port).transpose();
    // 名前の形を先に確かめる。
    if !valid_name(name) {
        return Err(format!(
            "ホスト名（英数字・.・-、各部分は 63 文字まで）か、ホスト名:ポート にしてください: {text:?}"
        ));
    }

    // ポートの結果で分ける。Ok(Some(port)) は「ポートがあって正しい」、Ok(None) は「ポートが無い」、Err は読めなかった。format!("{}:{port}", ...) で、先頭の 0 を外した数に直して返す。
    match port {
        Ok(Some(port)) => Ok(format!("{}:{port}", name.to_ascii_lowercase())),
        Ok(None) => Ok(name.to_ascii_lowercase()),
        Err(message) => Err(message),
    }
}

// ポート: 数字だけ（符号や空白は不可）で、1〜65535。
// text.parse::<u16>() は、文字を 0〜65535 の整数にする（::<u16> は型の指定）。ok() で Result を Option にし、filter で条件に合わないものを None にして、ok_or_else で、None のときだけエラーの文を作る。+1 や空白は、digits の確かめで外す。
fn parse_port(text: &str) -> Result<u16, String> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());

    text.parse::<u16>()
        .ok()
        .filter(|port| digits && *port != 0)
        .ok_or_else(|| format!("ポートは 1〜65535 の数字にしてください: {text:?}"))
}

// ホスト名: `.` で区切った部分が、どれも 1〜63 文字の英数字と `-` で、`-` で始まらず終わらない。
// split('.') は . で区切る。all(|label| ...) は、全部の部分が条件を満たすか。starts_with / ends_with は、先頭 / 末尾の文字を調べる。.. や a..b は、空の部分ができるので断られる。
fn valid_name(name: &str) -> bool {
    name.len() <= 253
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

#[cfg(test)]
mod tests {
    // テストでは、同じファイルの上の部分を super から使う。
    use super::{Guard, parse_allow_host};
    use crate::http::Request;

    // テスト用の補助関数。hosts.iter().map(ToString::to_string) は、ToString の to_string を関数として渡す書き方（|h| h.to_string() と同じ）。
    fn request(method: &str, hosts: &[&str]) -> Request {
        Request {
            fetch_sites: Vec::new(),
            hosts: hosts.iter().map(ToString::to_string).collect(),
            method: method.to_string(),
            origins: Vec::new(),
            path: "/".to_string(),
            query: String::new(),
        }
    }

    // Option の map(|response| response.status) は、Some のときだけ中の値を変える。
    fn status(guard: &Guard, request: &Request) -> Option<u16> {
        guard.check(request).map(|response| response.status)
    }

    #[test]
    // for host in [ ... ] は、配列の値を順に取り出して繰り返す。assert_eq!(左, 右, "{host}") の最後の文は、落ちたときに出す説明。None と比べるのは「通った」の意味。
    fn 許可された_host_の_get_と_head_は通る() {
        let guard = Guard::new(8787, &["paint.example.ts.net".to_string()]);

        for host in ["127.0.0.1:8787", "localhost:8787", "paint.example.ts.net"] {
            assert_eq!(status(&guard, &request("GET", &[host])), None, "{host}");
            assert_eq!(status(&guard, &request("HEAD", &[host])), None, "{host}");
        }
    }

    #[test]
    fn host_は大文字小文字を区別せずに比べる() {
        let guard = Guard::new(8787, &["Paint.Example.ts.net".to_string()]);

        assert_eq!(
            status(&guard, &request("GET", &["PAINT.example.TS.net"])),
            None
        );
        assert_eq!(status(&guard, &request("GET", &["LocalHost:8787"])), None);
    }

    #[test]
    // Some(403) と比べるのは「403 で断った」の意味。
    fn 一覧に無い_host_は_403() {
        let guard = Guard::new(8787, &[]);
        let hosts = [
            "evil.example",
            "127.0.0.1",
            "127.0.0.1:8788",
            "localhost",
            "127.0.0.1:8787.evil.example",
            "evil.example:8787",
            "",
        ];

        for host in hosts {
            assert_eq!(
                status(&guard, &request("GET", &[host])),
                Some(403),
                "{host:?}"
            );
        }
    }

    #[test]
    fn host_が無いか_2_つ以上あれば_403() {
        let guard = Guard::new(8787, &[]);

        assert_eq!(status(&guard, &request("GET", &[])), Some(403));
        assert_eq!(
            status(
                &guard,
                &request("GET", &["127.0.0.1:8787", "127.0.0.1:8787"])
            ),
            Some(403)
        );
        assert_eq!(
            status(&guard, &request("GET", &["127.0.0.1:8787", "evil.example"])),
            Some(403)
        );
    }

    #[test]
    // Some((405, vec![...])) は、状態と追加の見出しの組。map(|response| (response.status, response.extra)) で、組にして取り出す。
    fn get_と_head_以外は_405_で_allow_を返す() {
        let guard = Guard::new(8787, &[]);

        for method in [
            "POST", "PUT", "DELETE", "PATCH", "OPTIONS", "TRACE", "CONNECT", "get", "",
        ] {
            let response = guard
                .check(&request(method, &["127.0.0.1:8787"]))
                .map(|response| (response.status, response.extra));

            assert_eq!(
                response,
                Some((405, vec![("Allow", "GET, HEAD")])),
                "{method:?}"
            );
        }
    }

    #[test]
    fn 許可されていない_host_は_メソッドより先に断る() {
        let guard = Guard::new(8787, &[]);

        assert_eq!(
            status(&guard, &request("POST", &["evil.example"])),
            Some(403)
        );
    }

    #[test]
    // assert!(式, "説明") は、式が true でなければテストを落とす。is_err() は、Result が Err なら true。
    fn allow_host_は_ホスト名かホスト名とポートだけを受け付ける() {
        assert_eq!(
            parse_allow_host("Paint.Example.ts.net"),
            Ok("paint.example.ts.net".to_string())
        );
        assert_eq!(parse_allow_host("mac:8443"), Ok("mac:8443".to_string()));
        for bad in [
            "",
            ":80",
            "a:",
            "a:b",
            "a b",
            "a/b",
            "a@b",
            "a\r\nb",
            "日本語",
            "[::1]",
            "a:1:2",
        ] {
            assert!(parse_allow_host(bad).is_err(), "{bad:?}");
        }
    }

    // 許可された Host のリクエストに、Origin と Sec-Fetch-Site を付ける。
    // テスト用の補助関数。許可された Host のリクエストに、Origin と Sec-Fetch-Site を付ける。同じ名前 request で関数も変数も使える（関数と変数は別の名前の置き場）。
    fn from_site(origins: &[&str], fetch_sites: &[&str]) -> Request {
        let mut request = request("GET", &["127.0.0.1:8787"]);
        request.origins = origins.iter().map(ToString::to_string).collect();
        request.fetch_sites = fetch_sites.iter().map(ToString::to_string).collect();

        request
    }

    #[test]
    fn 同じ出所_origin_も_sec_fetch_site_も無い_は通る() {
        let guard = Guard::new(8787, &["paint.example.ts.net".to_string()]);
        let origins = [
            "http://127.0.0.1:8787",
            "http://localhost:8787",
            "http://LocalHost:8787",
            "https://paint.example.ts.net",
            "http://paint.example.ts.net",
        ];

        assert_eq!(status(&guard, &from_site(&[], &[])), None);
        for origin in origins {
            assert_eq!(status(&guard, &from_site(&[origin], &[])), None, "{origin}");
        }
        for site in ["same-origin", "none"] {
            assert_eq!(status(&guard, &from_site(&[], &[site])), None, "{site}");
        }
        assert_eq!(
            status(
                &guard,
                &from_site(&["http://127.0.0.1:8787"], &["same-site"])
            ),
            None
        );
    }

    #[test]
    // [ ... ] の配列を順に試す。{origin:?} は、Debug の形（引用符つき）で出す。空の文字も試す。
    fn 許可リストに無い_origin_と_null_は_403() {
        let guard = Guard::new(8787, &[]);
        let origins = [
            "http://evil.example",
            "http://evil.example:8787",
            "http://127.0.0.1:8788",
            "http://127.0.0.1",
            "http://127.0.0.1:8787.evil.example",
            "http://127.0.0.1:8787/",
            "http://127.0.0.1:8787/x",
            "ftp://127.0.0.1:8787",
            "127.0.0.1:8787",
            "null",
            "",
        ];

        for origin in origins {
            assert_eq!(
                status(&guard, &from_site(&[origin], &[])),
                Some(403),
                "{origin:?}"
            );
        }
        assert_eq!(
            status(
                &guard,
                &from_site(&["http://127.0.0.1:8787", "http://evil.example"], &[])
            ),
            Some(403)
        );
    }

    #[test]
    fn 他のサイトからと分かる_sec_fetch_site_は_403() {
        let guard = Guard::new(8787, &[]);

        for site in ["cross-site", "same-site", "foo", ""] {
            assert_eq!(
                status(&guard, &from_site(&[], &[site])),
                Some(403),
                "{site:?}"
            );
        }
        assert_eq!(
            status(&guard, &from_site(&["http://evil.example"], &["same-site"])),
            Some(403)
        );
        assert_eq!(
            status(
                &guard,
                &from_site(&["http://127.0.0.1:8787"], &["cross-site"])
            ),
            Some(403)
        );
        assert_eq!(
            status(&guard, &from_site(&[], &["same-origin", "same-origin"])),
            Some(403)
        );
    }

    #[test]
    // filter_map(|request| guard.check(request)) は、Some の値だけ集める。検査の順番が Host → Origin → メソッドであることを、返事の種類（forbidden_origin / forbidden_host）で確かめる。
    fn 出所の検査はメソッドの検査より先で_host_の検査より後() {
        let guard = Guard::new(8787, &[]);
        let mut post = from_site(&["http://evil.example"], &[]);
        post.method = "POST".to_string();
        let mut bad_host = from_site(&["http://evil.example"], &[]);
        bad_host.hosts = vec!["evil.example".to_string()];

        let kinds: Vec<String> = [post, bad_host]
            .iter()
            .filter_map(|request| guard.check(request))
            .map(|response| String::from_utf8_lossy(&response.body).into_owned())
            .collect();

        assert!(kinds[0].contains("forbidden_origin"));
        assert!(kinds[1].contains("forbidden_host"));
    }

    #[test]
    // &"a".repeat(64) は、長すぎる部分（64 文字）。& で借りて、&str の並びに混ぜる。
    fn allow_host_は正しいホスト名とポートだけ() {
        assert_eq!(
            parse_allow_host("a-b.c1.example"),
            Ok("a-b.c1.example".to_string())
        );
        assert_eq!(parse_allow_host("Mac:08443"), Ok("mac:8443".to_string()));
        assert_eq!(parse_allow_host("mac:65535"), Ok("mac:65535".to_string()));
        let bad = [
            "..",
            "-",
            "a..b",
            "-a",
            "a-",
            ".a",
            "a.",
            "a.-b.c",
            "a.b-.c",
            "mac:0",
            "mac:65536",
            "mac:99999",
            "mac:-1",
            "mac:+1",
            "mac: 80",
            &"a".repeat(64),
            &format!("{}.b", "a".repeat(64)),
        ];
        for text in bad {
            assert!(parse_allow_host(text).is_err(), "{text:?}");
        }
    }
}
