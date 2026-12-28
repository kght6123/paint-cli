// HTTP の読み取りと書き出し。リクエストの文字は httparse で読み、返事は自分で書く。接続は 1 回の返事で閉じる（Connection: close）ので、本文の長さの食い違いで次のリクエストが紛れ込む心配が無い。
// use は他のファイルや他のクレートの名前を使えるようにする（error.rs で説明済み）。serde_json::json は JSON を書いたとおりに作るマクロ。
use serde_json::json;
// { } の中の self は、io 自身（io::Result のように使う）を一緒に読み込む。Read と Write は、読む・書く道具の trait（できることの約束）。
use std::io::{self, Read, Write};
// TcpStream は、TCP でつながった 1 本の接続。Shutdown は、接続の片側（書く側など）を閉じるときの種類を表す enum。
use std::net::{Shutdown, TcpStream};
// AtomicBool は、スレッドの間で安全に読み書きできる true / false。Ordering は、その操作の順番の約束（server.rs で説明済み）。
use std::sync::atomic::{AtomicBool, Ordering};
// Duration は時間の長さ、Instant は「いま」の時刻（時計が戻らない、時間を測る用の時刻）。
use std::time::{Duration, Instant};

// 見出し全体（1 行目と見出し）の上限。超えたら 431。
// const は、変わらない値（定数）。usize は、大きさや個数を表す符号なしの整数。16 * 1024 は 16 KiB。
const MAX_HEAD_BYTES: usize = 16 * 1024;
// 見出しの数の上限。超えたら 431。
// 同じ形の定数。見出しの行の数の上限。
const MAX_HEADERS: usize = 64;
// 返事のあとで、残りの入力を捨てて待つ時間と量の上限（本文つきのリクエストに 405 を返したとき、閉じる時の RST で返事が消えないように）。
// u64 は 64 ビットの符号なしの整数。_ ではなく、型を数字の後ろに付けた書き方（0_u8 など）も同じ意味。
const DRAIN_BYTES: u64 = 64 * 1024;
// Duration::from_secs(1) は 1 秒の長さ。const の中で呼べる関数だけが使える。
const DRAIN_TIME: Duration = Duration::from_secs(1);

// すべての返事に付ける、セキュリティの見出し。CORS（Access-Control-*）は付けない。
// CSP は、自分のオリジン以外から何も読み込ませない（外部 CDN も、埋め込みも、フォームの送信先も）。
// &str は借りた文字列。定数の文字列は、プログラムの最後まである。\r\n は、行の終わり（HTTP の改行は CR LF の 2 文字）。
const SECURITY_HEADERS: &str = "Content-Security-Policy: default-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\nCache-Control: no-store\r\nCross-Origin-Resource-Policy: same-origin\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\n";

// 開いたままの接続に書き続ける処理。接続ごとのスレッドの中で 1 回だけ動き、返ったら接続を閉じる。
// type は、型の別名。Box<dyn FnOnce(&mut Stream<'_>)> は、「Stream を借りて 1 回だけ動かせる関数」を箱に入れたもの。FnOnce は、1 回だけ呼べるクロージャ。'_ は、ライフタイムをコンパイラにまかせる印。
pub type Follow = Box<dyn FnOnce(&mut Stream<'_>)>;

// リクエストを読めなかった理由。Closed は、相手が途中で切った・遅すぎた（返事は書かない）。
// enum は「いくつかの形のうちどれか」の型。pub は外のファイルからも使える印。ここは、値を持たない形が 3 つ。
pub enum ReadFailure {
    Closed,
    Malformed,
    TooLarge,
}

// 読み取ったリクエスト。hosts は Host の見出しの値を全部（ちょうど 1 つが正しい）。query は ? の後ろ（無ければ空）。
// struct は、いくつかの値をまとめる型。pub の付いたフィールドは、外から読める。Vec<String> は、String を並べて持つ可変長の並び。
pub struct Request {
    // Sec-Fetch-Site の見出しの値を全部（ブラウザが付ける。どのサイトからのリクエストかを表す）。
    // Vec<String> は、見出しの値を並べて持つ（見出しが重なっていれば、全部入る）。
    pub fetch_sites: Vec<String>,
    pub hosts: Vec<String>,
    pub method: String,
    // Origin の見出しの値を全部（ブラウザが、別のサイトのページからのリクエストなどに付ける）。
    // Origin は、別のサイトのページからのリクエストなどに、ブラウザが付ける。
    pub origins: Vec<String>,
    pub path: String,
    pub query: String,
}

// 返事。extra は、状態ごとの追加の見出し（Allow など）。
// &'static str は、プログラムの最後まで生きる借りた文字列（直接書いた "..." がそれ）。Vec<(&'static str, &'static str)> は、2 つの文字の組（タプル）の並び。
pub struct Response {
    pub body: Vec<u8>,
    pub content_type: &'static str,
    pub extra: Vec<(&'static str, &'static str)>,
    // 返事のあとも接続を開いたまま、イベントを流し続ける処理（SSE）。Some のときは、Content-Length を付けない。
    // Option は、あれば Some、無ければ None。通常の返事は None。
    pub follow: Option<Follow>,
    pub status: u16,
}

// impl 型 { } は、その型にメソッド（型に結びついた関数）を足す。
// 開いたままの接続。イベントを書く（send）ことと、相手が切ったか・サーバーが止められたかを見る（is_open）ことができる。
// 'a は、ライフタイムの名前。stopped と tcp は、借りた値で、この Stream が生きている間だけ使える。
pub struct Stream<'a> {
    stopped: &'a AtomicBool,
    tcp: &'a mut TcpStream,
}

// impl<'a> は、ライフタイムの名前 'a を使う impl。
impl<'a> Stream<'a> {
    #[must_use]
    // Self { stopped, tcp } は、フィールドと同じ名前の変数を、名前だけで書く省略。
    pub fn new(tcp: &'a mut TcpStream, stopped: &'a AtomicBool) -> Self {
        Self { stopped, tcp }
    }

    // まだ続けてよいか。止める指示が出ていない、かつ、相手が閉じていない（読もうとすると 0 バイト = 閉じた）。データを消費しない peek で調べるので、待たない。
    #[must_use]
    // load は、原子の値を読む。peer_closed は、相手が閉じたか（下に定義）。! は否定。
    pub fn is_open(&self) -> bool {
        !self.stopped.load(Ordering::Acquire) && !peer_closed(self.tcp)
    }

    /// 文字をそのまま書いて、すぐ送り出す。
    /// # Errors
    /// 相手が切れている・書けないとき。
    // write_all は、バイトを全部書く。flush は、たまっている分をすぐ送り出す（イベントがすぐ届くように）。
    pub fn send(&mut self, text: &str) -> io::Result<()> {
        self.tcp.write_all(text.as_bytes())?;

        self.tcp.flush()
    }
}

impl Response {
    // JSON のエラーの返事。{"error":{"kind":…,"message":…}}。message は呼ぶ側が決めた文字だけを入れる（リクエストの値は入れない）。
    // must_use は、戻り値を使わずに捨てると警告を出す指示（error.rs で説明済み）。
    #[must_use]
    // fn は関数の定義。-> の後ろが戻り値の型。Self は impl の対象の型（ここでは Response）。status: u16 は 0〜65535 の整数。
    pub fn error(status: u16, kind: &str, message: &str) -> Self {
        // json!({ ... }) は、JSON を書いた形のまま Value にする。{ "kind": kind } の kind は、変数の値が入る。to_string() で JSON の文字にする。
        let body = json!({ "error": { "kind": kind, "message": message } }).to_string();

        Self {
            // into_bytes() は、String を持ち主ごとバイトの並び（Vec<u8>）にする。複製しない。
            body: body.into_bytes(),
            content_type: "application/json; charset=utf-8",
            // Vec::new() は、空の並びを作る。フィールドの名前と値を書く Self { 名前: 値, ... } の形で、Response を作っている。
            extra: Vec::new(),
            follow: None,
            status,
        }
    }

    // 200 の JSON の返事。
    #[must_use]
    pub fn json(value: &serde_json::Value) -> Self {
        Self {
            body: value.to_string().into_bytes(),
            content_type: "application/json; charset=utf-8",
            extra: Vec::new(),
            follow: None,
            status: 200,
        }
    }

    // 200 の PNG の返事。
    #[must_use]
    pub fn png(body: Vec<u8>) -> Self {
        Self {
            body,
            content_type: "image/png",
            extra: Vec::new(),
            follow: None,
            status: 200,
        }
    }

    // 200 の SSE（text/event-stream）の返事。本文は follow が書き続ける。途中のプロキシにためさせない見出しを付ける。
    #[must_use]
    // vec![("X-Accel-Buffering", "no")] は、1 つだけの並び。この見出しは、途中のプロキシ（nginx など）に、返事をためずにすぐ流すよう頼む。follow: Some(follow) で、流す処理を持たせる。
    pub fn events(follow: Follow) -> Self {
        Self {
            body: Vec::new(),
            content_type: "text/event-stream; charset=utf-8",
            extra: vec![("X-Accel-Buffering", "no")],
            follow: Some(follow),
            status: 200,
        }
    }

    // 200 の静的ファイルの返事（埋め込んだ画面）。種類は呼ぶ側が決める。body: &[u8] は、借りたバイトの並び。to_vec() で、持ち主のいる Vec<u8> に複製する（埋め込んだ表は借り物なので、返事にそのまま持たせられない）。
    #[must_use]
    pub fn file(body: &[u8], content_type: &'static str) -> Self {
        Self {
            body: body.to_vec(),
            content_type,
            extra: Vec::new(),
            follow: None,
            status: 200,
        }
    }

    #[must_use]
    // html は、本文の文字から、200 の HTML の返事を作る。&str で借りた文字を、as_bytes().to_vec() で、バイトの並びに複製して持つ。
    pub fn html(body: &str) -> Self {
        Self {
            body: body.as_bytes().to_vec(),
            content_type: "text/html; charset=utf-8",
            extra: Vec::new(),
            follow: None,
            status: 200,
        }
    }
}

// 返事のあとの後始末。書く側を閉じて（FIN を送る）、相手が送り終えていない分を少しだけ捨てて読む。
// &mut TcpStream は、書き換えもする借り方（接続の状態を変えるため）。戻り値の型は無い（何も返さない）。
pub fn finish(stream: &mut TcpStream) {
    // 失敗しても、すでに切れているだけなので、続けて閉じる。
    // shutdown(Shutdown::Write) は、書く側だけを閉じて、相手に「もう送らない」と知らせる。結果は Result（成功か失敗）。
    let closed = stream.shutdown(Shutdown::Write);
    // is_ok() は、Result が Ok なら true。&& は「かつ」で、左が false なら右は動かさない。
    if closed.is_ok() && stream.set_read_timeout(Some(DRAIN_TIME)).is_ok() {
        // io::copy(読み手, 書き手) は、読み手が終わるまで書き手に写す。io::sink() は、書かれたものを全部捨てる書き手。Read::take(読み手, n) は、最大 n バイトで終わる読み手にする。let _ = は、結果（失敗も）を使わずに捨てる印。&*stream は、&mut の借りを、読むだけの借り & にし直す書き方。
        let _ = io::copy(&mut Read::take(&*stream, DRAIN_BYTES), &mut io::sink());
    }
}

// 待たない後始末。満杯の 503 のように、受け付けのスレッドで動かすときに使う。書く側を閉じ、すでに届いている分だけを捨てて、すぐ戻る。
// set_nonblocking(true) は、読むときに待たない設定。届いている分が無ければ、WouldBlock という失敗で io::copy が終わる。
pub fn finish_now(stream: &mut TcpStream) {
    // 失敗しても、すでに切れているだけなので、続けて閉じる。
    let closed = stream.shutdown(Shutdown::Write);
    if closed.is_ok() && stream.set_nonblocking(true).is_ok() {
        let _ = io::copy(&mut Read::take(&*stream, DRAIN_BYTES), &mut io::sink());
    }
}

// リクエストの見出しまでを読む。本文は読まない（書き込みの口が無いので、使わない）。deadline を過ぎたら、遅い相手として切る。
// impl Read は「Read の約束を満たす何か」を受け取る書き方。ふつうは TcpStream、テストでは偽物を入れられる。Result<成功の型, 失敗の型> は、成功か失敗か。
pub fn read_request(stream: &mut impl Read, deadline: Instant) -> Result<Request, ReadFailure> {
    // let mut は、あとで中身を変える変数。ここでは、読んだバイトをためる空の並び。
    let mut buffer = Vec::new();
    // [値; 個数] は、同じ値を個数だけ並べた配列。ここは、0 の u8（1 バイト）が 2048 個。一度に読む入れ物。
    let mut chunk = [0_u8; 2048];

    // loop は、break か return で抜けるまで繰り返す。
    loop {
        // read(&mut chunk) は、入れ物に読んだバイトを入れて、読んだ数を返す（0 は、相手が閉じた）。map_err(|_| 値) は、失敗のときだけ別の失敗の値に変える。|_| は、使わない引数を受け取るクロージャ（その場で書く無名関数）。? は、失敗ならその場で関数を抜けて Err を返す。
        let read = stream.read(&mut chunk).map_err(|_| ReadFailure::Closed)?;
        // || は「または」。Instant::now() は、いまの時刻。時刻どうしは > で比べられる。return Err(...) は、関数をここで終えて失敗を返す。
        if read == 0 || Instant::now() > deadline {
            return Err(ReadFailure::Closed);
        }
        // extend_from_slice は、並びの後ろに別の並びを足す。&chunk[..read] は、配列の先頭から read 個までを借りた範囲（スライス）。
        buffer.extend_from_slice(&chunk[..read]);
        // if let 形 = 値 { } は、形が合うときだけ中身を取り出して実行する。Some(parsed) は、値があるとき（Option の Some）。None は「まだ足りない」ので、次の読みに進む。
        if let Some(parsed) = parse(&buffer) {
            return parsed;
        }
        // len() は、並びの長さ（個数）。
        if buffer.len() > MAX_HEAD_BYTES {
            return Err(ReadFailure::TooLarge);
        }
    }
}

// 返事を書く。head_only のときは、見出しだけ（HEAD。Content-Length は GET と同じ）。
// 引数が長いときは、1 つずつ行を分けて書く。impl Write は「Write の約束を満たす何か」。io::Result<()> の () は、成功しても返す値は無いという意味。bool は true か false。
pub fn write_response(
    stream: &mut impl Write,
    response: &Response,
    head_only: bool,
) -> io::Result<()> {
    // iter() は、並びを順に見る道具。map(|(name, value)| ...) は、組を 2 つの変数に分けて受け取り、文字に変える。collect() は、できた文字を 1 つの String につなげる（型 String の指定で決まる）。
    let extra: String = response
        .extra
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    // format! は、文字を組み立てるマクロ。{} は、後ろに並べた値を順に入れる。{SECURITY_HEADERS} のように、中に名前を書くと、その名前の定数や変数を入れる。
    // if を式として使う（どちらの腕も String）。流す返事は長さを決められないので、Content-Length は付けない（接続を閉じるまでが本文）。
    let length = if response.follow.is_some() {
        String::new()
    } else {
        format!("Content-Length: {}\r\n", response.body.len())
    };
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\n{length}Connection: close\r\n{SECURITY_HEADERS}{extra}\r\n",
        response.status,
        reason(response.status),
        response.content_type,
    );
    // write_all は、バイトを全部書く。as_bytes() は、文字をバイトの並びとして借りる。
    stream.write_all(head.as_bytes())?;
    // ! は「でない」（否定）。HEAD のときは、本文を書かない。
    if !head_only {
        stream.write_all(&response.body)?;
    }

    // flush は、たまっている分を送り切る。最後の式で ; が無いので、この結果がそのまま戻り値になる。
    stream.flush()
}

// 見出しが全部そろっていればリクエストにする。まだ足りなければ None（もっと読む）。
// Option<Result<...>> は、「まだ足りない（None）」か「結果が出た（Some(Ok か Err)）」かを表す入れ子の型。
fn parse(buffer: &[u8]) -> Option<Result<Request, ReadFailure>> {
    // httparse::EMPTY_HEADER は、空の見出し 1 つ。配列に MAX_HEADERS 個並べて、読んだ見出しを入れる場所にする。
    let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
    // httparse::Request::new は、読む入れ物を作る。見出しの配列を &mut で貸す（書き込ませる）。
    let mut parsed = httparse::Request::new(&mut headers);

    // match は、値の形ごとに処理を分ける（error.rs で説明済み）。parse は、バイトを読んで、見出しが全部そろった（Complete）か足りない（Partial）かを返す。
    match parsed.parse(buffer) {
        // Complete(_) の _ は、中の値（読み終えたバイト数）を使わない印。
        Ok(httparse::Status::Complete(_)) => Some(to_request(&parsed)),
        Ok(httparse::Status::Partial) => None,
        Err(httparse::Error::TooManyHeaders) => Some(Err(ReadFailure::TooLarge)),
        // Err(_) は、ほかの失敗全部。_ は「何でもよい」。httparse の失敗の種類が増えても、読めないリクエストとして 400 にする。
        Err(_) => Some(Err(ReadFailure::Malformed)),
    }
}

// match の腕は 数 => 値。最後の _ => は、残り全部。数（u16）の match は、全部の値を書き切れないので、_ が要る。
// 相手が接続を閉じたか。peek は、読んだデータを消さずに先頭を見る。0 バイトが読めたら閉じている。待たされた（WouldBlock）なら、まだ開いている。
// match の腕: Ok(0) は、0 バイト読めた＝相手が閉じた。Ok(_) は、データが来ている（まだ開いている）。Err のとき、WouldBlock（まだ何も来ていない）は開いている、それ以外のエラーは閉じたとみなす。
// 限界（コードでは直さない）: (1) 相手が書く側だけ閉じた（半クローズ。読む側は開けたまま）場合も、0 バイトが読めるので「閉じた」とみなして流れを終える。ブラウザの EventSource は半クローズしないので問題にならない。(2) 相手がリクエストのあとに余計なバイトを送ってくると Ok(_) になり、「開いている」と数える。この場合は、閉じたことに気づくのが、次に書いて失敗したとき（keep-alive の間隔まで）に遅れる。どちらも、枠（MAX_STREAMS）が長く残るだけで、他の接続の邪魔にはならない。
fn peer_closed(tcp: &TcpStream) -> bool {
    match peek_now(tcp) {
        Ok(0) => true,
        Ok(_) => false,
        Err(error) => error.kind() != io::ErrorKind::WouldBlock,
    }
}

// 待たずに先頭の 1 バイトを見て、接続を元の（待つ）形に戻す。
// peek は、読んだデータを消さずに先頭を見る。見たあとで、接続を元の（待つ）形に戻す。
fn peek_now(tcp: &TcpStream) -> io::Result<usize> {
    let peeked = peek_nonblocking(tcp);
    tcp.set_nonblocking(false)?;

    peeked
}

// いっときだけ非ブロッキング（待たない）にして、先頭の 1 バイトを見る。
// set_nonblocking(true) は、データが無いときに待たず、すぐ WouldBlock のエラーを返す設定。&mut [0_u8; 1] は、1 バイトの入れ物を作って、その場で貸す。
fn peek_nonblocking(tcp: &TcpStream) -> io::Result<usize> {
    tcp.set_nonblocking(true)?;

    tcp.peek(&mut [0_u8; 1])
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    }
}

// 名前が合う見出しの値を、全部（前後の空白を外して）集める。名前は大文字小文字を区別しない。
// 名前が合う見出しだけを filter で残し、値を文字にして集める（Host・Origin・Sec-Fetch-Site で同じ形）。&httparse::Request は、読んだ結果を借りる。
fn header_values(parsed: &httparse::Request, name: &str) -> Vec<String> {
    parsed
        .headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case(name))
        .map(|header| String::from_utf8_lossy(header.value).trim().to_string())
        .collect()
}

// httparse の結果から、自分の Request を作る。HTTP/1.0 と 1.1 だけ受ける。
// &httparse::Request は、httparse が読んだ結果を借りる。
fn to_request(parsed: &httparse::Request) -> Result<Request, ReadFailure> {
    // let 形 = 値 else { } は、形が合わなければ else の中（必ず抜ける）に進む。3 つの値を ( ) でまとめて（タプル）、全部が Some で、さらに版が 0 か 1（| は「または」）のときだけ、先に進む。
    let (Some(method), Some(target), Some(0 | 1)) = (parsed.method, parsed.path, parsed.version)
    else {
        return Err(ReadFailure::Malformed);
    };
    // split_once('?') は、最初の ? で 2 つに分ける（なければ None）。unwrap_or(値) は、None のときの代わりの値。ここは、? が無ければ（道全体, 空の文字）。
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    // filter(|header| 条件) は、条件に合うものだけ残す。eq_ignore_ascii_case は、大文字小文字を区別せずに比べる（見出しの名前は区別しない決まり）。String::from_utf8_lossy は、バイトを文字にする（読めない部分は代わりの記号にする）。trim() は前後の空白を外す。collect() で Vec<String> にする。
    // hosts と同じ形で、origins と fetch_sites も下で集める。
    let hosts = header_values(parsed, "host");
    // Ok(値) は成功。フィールドと同じ名前の変数は、hosts, のように名前だけで書ける（省略）。
    Ok(Request {
        // フィールドの名前: 値 の形で書く（hosts は名前だけの省略）。
        fetch_sites: header_values(parsed, "sec-fetch-site"),
        hosts,
        method: method.to_string(),
        origins: header_values(parsed, "origin"),
        path: path.to_string(),
        query: query.to_string(),
    })
}

// cfg(test) は、テストのときだけ組み込む指示。mod tests { } は、テストをまとめる入れ物（error.rs で説明済み）。
#[cfg(test)]
mod tests {
    // super は、1 つ上（このファイル）。そこから使う名前を取り込む。
    use super::{ReadFailure, Request, Response, read_request, write_response};
    use std::io::{self, Read};
    use std::time::{Duration, Instant};

    // 1 回の read で、決まった数のバイトだけ返す読み手（途中で切れた入力を作る）。
    // 'a は、ライフタイム（借りた値がいつまで生きるか）の名前。bytes は、借りたバイトの並びで、'a の間だけ使える。
    struct Trickle<'a> {
        bytes: &'a [u8],
        step: usize,
    }

    // impl トレイト for 型 は、型にトレイトを実装する。Trickle<'_> の '_ は、ライフタイムをコンパイラにまかせる印。Read を実装すると、read_request に渡せる。
    impl Read for Trickle<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            // min は、2 つの小さいほう。3 つの値の最小を取って、「1 回に返す数」を決める。
            let count = self.step.min(self.bytes.len()).min(buffer.len());
            // copy_from_slice は、同じ長さの並びに中身を写す。[..count] は、先頭から count 個。
            buffer[..count].copy_from_slice(&self.bytes[..count]);
            // [count..] は、count 個目から最後まで。返した分を先頭から外して、残りだけ持つ。
            self.bytes = &self.bytes[count..];
            Ok(count)
        }
    }

    fn read(text: &[u8], step: usize) -> Result<Request, ReadFailure> {
        read_request(
            &mut Trickle { bytes: text, step },
            Instant::now() + Duration::from_secs(5),
        )
    }

    // メモリ上の Vec<u8> も Write を満たすので、ファイルや接続の代わりに使える。expect("...") は、失敗なら説明つきで止まる（テストの中だけ許す）。
    fn written(response: &Response, head_only: bool) -> String {
        // String::from_utf8(out) は、バイトを文字にする（UTF-8 でなければ失敗）。
        let mut out = Vec::new();
        write_response(&mut out, response, head_only).expect("メモリへの書き込みは失敗しない");

        String::from_utf8(out).expect("UTF-8")
    }

    #[test]
    // テストの名前は日本語（#[test] が付いた関数）。assert_eq!(左, 右) は、2 つが等しくなければテストを落とす。
    fn 見出しからメソッド_道_問い合わせ_host_を読む() {
        // ok() は、Result を Option にする（失敗は None）。expect("...") は、None なら説明つきで止まる。vec![...] は、値を並べて Vec を作るマクロ。
        let request = read(
            b"GET /api/diff?from=cp-0001&to=cp-0002 HTTP/1.1\r\nHost: 127.0.0.1:8787\r\nAccept: */*\r\n\r\n",
            4096,
        )
        .ok()
        .expect("読めるはず");

        assert_eq!(request.method, "GET");
        assert_eq!(request.path, "/api/diff");
        assert_eq!(request.query, "from=cp-0001&to=cp-0002");
        assert_eq!(request.hosts, vec!["127.0.0.1:8787".to_string()]);
    }

    #[test]
    fn バイトが1つずつ届いても_見出しがそろうまで読み続ける() {
        let request = read(b"HEAD / HTTP/1.0\r\nhost: a\r\nHOST: b\r\n\r\n", 1)
            .ok()
            .expect("読めるはず");

        assert_eq!(request.method, "HEAD");
        assert_eq!(request.hosts, vec!["a".to_string(), "b".to_string()]);
    }

    #[test]
    // &b"..."[..] は、バイト列のリテラル（b""）を、スライスにして並べる書き方。matches!(値, 形) は、値がその形に当てはまるかを true か false で返す。
    fn 壊れたリクエストと_対応しない版は_malformed() {
        for text in [
            &b"hello\r\n\r\n"[..],
            b"GET / HTTP/2.0\r\n\r\n",
            b"GET / HTTP/1.1\r\nBad Header\r\n\r\n",
            b"\x00\x01\x02\r\n\r\n",
        ] {
            assert!(matches!(read(text, 4096), Err(ReadFailure::Malformed)));
        }
    }

    #[test]
    fn 大きすぎる見出しと多すぎる見出しは_too_large() {
        // "a".repeat(20_000) は、文字を 2 万回つなげる。数字の _ は読みやすくする区切り（値は変わらない）。
        let big = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(20_000));
        let many = format!("GET / HTTP/1.1\r\n{}\r\n", "A: b\r\n".repeat(100));

        assert!(matches!(
            read(big.as_bytes(), 4096),
            Err(ReadFailure::TooLarge)
        ));
        assert!(matches!(
            read(many.as_bytes(), 4096),
            Err(ReadFailure::TooLarge)
        ));
    }

    #[test]
    fn 途中で切れたら_closed_で返事は書かない() {
        assert!(matches!(
            read(b"GET / HTTP/1.1\r\nHost: a", 4096),
            Err(ReadFailure::Closed)
        ));
    }

    #[test]
    fn 期限を過ぎたら_closed() {
        let result = read_request(
            &mut Trickle {
                bytes: b"GET / HTTP/1.1\r\nHost: a\r\n\r\n",
                step: 1,
            },
            Instant::now() - Duration::from_secs(1),
        );

        assert!(matches!(result, Err(ReadFailure::Closed)));
    }

    #[test]
    fn 返事は長さと_セキュリティの見出しを持ち_cors_の見出しは持たない() {
        let text = written(&Response::html("abc"), false);

        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(text.contains("Content-Length: 3\r\n"));
        assert!(text.contains("Connection: close\r\n"));
        assert!(text.contains("Content-Security-Policy: default-src 'self'"));
        assert!(text.contains("X-Content-Type-Options: nosniff\r\n"));
        assert!(!text.to_ascii_lowercase().contains("access-control-"));
        assert!(text.ends_with("\r\n\r\nabc"));
    }

    #[test]
    fn head_は同じ長さの見出しだけを書く() {
        let text = written(&Response::html("abc"), true);

        assert!(text.contains("Content-Length: 3\r\n"));
        assert!(text.ends_with("\r\n\r\n"));
    }

    #[test]
    fn エラーの返事は_json_で_追加の見出しも書く() {
        let mut response = Response::error(405, "method_not_allowed", "だめ");
        response.extra.push(("Allow", "GET, HEAD"));

        let text = written(&response, false);

        assert!(text.starts_with("HTTP/1.1 405 Method Not Allowed\r\n"));
        assert!(text.contains("Allow: GET, HEAD\r\n"));
        assert!(text.contains("application/json"));
        assert!(text.ends_with(r#"{"error":{"kind":"method_not_allowed","message":"だめ"}}"#));
    }
}
