fn main() {
    println!("plain main");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .enable_io()
        .build()
        .unwrap();
    println!("runtime built");
    rt.block_on(async {
        println!("in block_on");
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await;
        println!("bind: {:?}", l.map(|x| x.local_addr()));
    });
    println!("done");
}
