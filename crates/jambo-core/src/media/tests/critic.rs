//! O que um agente que só procurava falhas achou, uma prova por falha.

use super::{
    trial::{self, Arrived, Trial},
    *,
};

const SCREEN: Track = Track::Video(VideoTrack::Screen);

/// A internet cai de 10 Mbps pra `to` no sexto segundo, com a tela pesada saindo.
async fn after_the_drop(relayed: bool, to: u64) -> (Measured, f64, f64) {
    const AT: f64 = 6.0;
    let _alone = MEASURING.lock().await;
    let secs = Duration::from_secs_f64(AT);
    let m = if relayed {
        let relay = Relay::open(Limits {
            bps: 10_000_000,
            delay: Duration::from_millis(30),
        });
        let (ana, beto) = relayed_pair(&relay, V6).await;
        let drop_it = async {
            tokio::time::sleep(secs).await;
            relay.set_bps(to);
        };
        let measure = measure_pair(ana, beto, Some(20_000_000), true, 18);
        tokio::join!(measure, drop_it).0
    } else {
        let road = home(10, 0.0);
        let (ana, beto, net) = far_pair(Timing::default(), road, road).await;
        let drop_it = async {
            tokio::time::sleep(secs).await;
            net.both(|road| road.bps = to);
        };
        let measure = measure_pair(ana, beto, Some(20_000_000), true, 18);
        tokio::join!(measure, drop_it).0
    };
    // Conta a volta desde pouco antes: a voz dita ali já pega a fila.
    let (back, later) = m.settled(AT - 0.3, 100.0);
    let p95 = m.after(AT, 0.95);
    println!(
        "queda 10 -> {} Mbps, {}: voz p50 {:.0}, p95 {:.0} (depois da queda {p95:.0}), máx {:.0} ms, {:.1}% perdida, volta em {back:.1} s, {later} atrasadas depois; tela {:.1} Mbps, trava {:.1} s",
        to / 1_000_000,
        if relayed { "intermediário" } else { "direto" },
        m.at(0.5),
        m.at(0.95),
        m.at(1.0),
        m.lost(),
        m.video_bps / 1e6,
        m.freeze,
    );
    (m, p95, back)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_internet_piora_e_a_voz_continua() {
    for relayed in [false, true] {
        let (m, p95, back) = after_the_drop(relayed, 2_000_000).await;
        assert!(p95 < 300.0, "p95 {p95:.0} ms");
        assert!(back <= 3.3, "voltou em {back:.1} s");
        assert!(m.lost() < 8.0, "{:.1}% perdida", m.lost());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_internet_piora_muito_e_a_voz_continua() {
    for relayed in [false, true] {
        let (m, p95, back) = after_the_drop(relayed, 1_000_000).await;
        assert!(p95 < 300.0, "p95 {p95:.0} ms");
        assert!(back <= 3.3, "voltou em {back:.1} s");
        assert!(m.lost() < 12.0, "{:.1}% perdida", m.lost());
    }
}

/// Um roteador que quase não guarda fila: a internet cheia só aparece como perda.
#[tokio::test(flavor = "multi_thread")]
async fn roteador_de_fila_curta_tambem_segura_a_tela() {
    let _alone = MEASURING.lock().await;
    let road = Road {
        queue: 6_000,
        ..home(2, 0.0)
    };
    let (ana, beto, _net) = far_pair(Timing::default(), road, road).await;
    let m = measure_pair(ana, beto, Some(20_000_000), true, 15).await;
    println!(
        "fila curta: voz p95 {:.0}, máx {:.0} ms, {:.1}% perdida; tela {:.2} Mbps, trava {:.1} s",
        m.at(0.95),
        m.at(1.0),
        m.lost(),
        m.video_bps / 1e6,
        m.freeze,
    );
    assert!(m.at(0.95) < 150.0 && m.lost() < 5.0);
    assert!(m.video_bps > 700_000.0 && m.freeze < 1.5);
}

/// Três pessoas vendo a tela pela mesma subida, que cai de 10 pra 0,5 Mbps por 5 s. Devolve,
/// de cada uma, o p95 na queda, o pior e em quantos segundos a voz voltou.
async fn three_share_the_upload(screen_sound: bool) -> Vec<(f64, f64, f64)> {
    const AT: f64 = 12.0;
    let _alone = MEASURING.lock().await;
    let mut keys = keys::<4>().into_iter();
    let timing = Timing::default();
    let ana = Arc::new(Pc::open(keys.next().unwrap(), V4, timing).await);
    let road = home(10, 0.0);
    let mut friends = Vec::new();
    for key in keys {
        let friend = Pc::open(key, V6, timing).await;
        let net = Net::open(ana.addr(), friend.addr(), road, Road::GOOD);
        ana.finds(&friend.endpoint, net.for_v4);
        friend.finds(&ana.endpoint, net.for_v6);
        if let Some((_, first)) = friends.first() {
            net.share_upload(first);
        }
        friends.push((friend, net));
    }
    ana.media.start(SCREEN);
    if screen_sound {
        ana.media.start(Track::Sound(SoundTrack::Screen));
    }
    for (friend, _) in &friends {
        together(&ana, friend).await;
        friend
            .media
            .watch(&ana.id(), VideoTrack::Screen, true)
            .unwrap();
    }
    let clock = Instant::now();
    let speaker = ana.clone();
    let talk = std::thread::spawn(move || {
        for n in 0..1_250 {
            let now = clock.elapsed().as_micros() as u64;
            let _ = speaker
                .media
                .send_sound(SoundTrack::Voice, say(now, &[1; 160]));
            // 140 kbps, como o som da tela de verdade.
            let _ = speaker
                .media
                .send_sound(SoundTrack::Screen, say(now, &[1; 350]));
            let next = clock + Duration::from_millis(20) * (n + 1);
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
        }
    });
    let mut heard: Vec<Vec<(f64, f64)>> = vec![Vec::new(); 3];
    // Como o app: decide uma vez por segundo, sobe 13% e desce com fila.
    let (mut bps, mut decide, mut frame) = (0.0f64, 1.5, 0.0);
    let (mut dropped, mut back) = (false, false);
    let mut frames = Vec::new();
    while !talk.is_finished() {
        let at = clock.elapsed().as_secs_f64();
        if at >= AT && !dropped {
            dropped = true;
            for (_, net) in &friends {
                net.both(|road| road.bps = 500_000);
            }
        }
        if at >= AT + 5.0 && !back {
            back = true;
            for (_, net) in &friends {
                net.both(|road| road.bps = 10_000_000);
            }
        }
        if at >= decide {
            decide += 1.0;
            let links = ana.media.links();
            let queue = links.iter().filter_map(|l| l.queue_ms).max().unwrap_or(0);
            let least = links.iter().filter_map(|l| l.bandwidth_bps).min();
            let most = least.map_or(300e3, |band| band as f64 * 0.8);
            bps = if queue > 40 { bps * 0.7 } else { bps * 1.13 };
            bps = bps.min(most).max(150e3);
        }
        if bps > 0.0 && at >= frame {
            frame = at + 1.0 / 30.0;
            let need = MediaEvent::NeedKeyframe {
                track: VideoTrack::Screen,
                layer: Layer::Good,
            };
            let asks = {
                let mut events = ana.events.lock().unwrap();
                let before = events.len();
                events.retain(|e| *e != need);
                before - events.len()
            };
            let size = bps / 8.0 / 30.0 * if asks > 0 { 5.0 } else { 1.0 };
            let out = OutFrame {
                time_us: 0,
                key: asks > 0,
                data: vec![7; size as usize].into(),
            };
            let _ = ana.media.send_video(VideoTrack::Screen, Layer::Good, out);
        }
        for ((friend, _), heard) in friends.iter().zip(&mut heard) {
            let now = clock.elapsed().as_micros() as f64;
            let line = friend.hear().into_iter();
            let line = line.filter(|p| p.track == SoundTrack::Voice);
            heard.extend(line.map(|p| (p.time_us as f64 / 1e6, (now - p.time_us as f64) / 1e3)));
            drain_video(friend, &mut frames);
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    let results = heard.into_iter().map(|line| {
        let m = Measured {
            sent: 1_250,
            voice: Vec::new(),
            line,
            video_bps: 0.0,
            frames: 0,
            freeze: 0.0,
        };
        let (back, later) = m.settled(AT - 0.3, 100.0);
        let (p95, worst) = (m.after(AT, 0.95), m.after(AT, 1.0));
        println!(
            "três na mesma subida, som da tela {screen_sound}, 10 -> 0,5 Mbps por 5 s: p95 {p95:.0}, máx {worst:.0} ms, volta em {back:.1} s, {later} atrasadas depois, chegaram {} de 1250",
            m.line.len()
        );
        (p95, worst, back)
    });
    results.collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn tres_dividindo_a_subida_que_cai_e_a_voz_volta() {
    // Com o som da tela junto, o que sai antes de a queda aparecer já dá mais de meio segundo
    // de fila: aí vale a volta, e não o p95.
    for (screen_sound, most) in [(false, 300.0), (true, 600.0)] {
        for (p95, _, back) in three_share_the_upload(screen_sound).await {
            assert!(p95 < most, "p95 {p95:.0} ms");
            assert!(back <= 3.3, "voltou em {back:.1} s");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "demora minutos e mostra números"]
async fn bancada_da_queda_de_banda() {
    for _ in 0..3 {
        for relayed in [false, true] {
            for to in [2_000_000, 1_000_000] {
                after_the_drop(relayed, to).await;
            }
        }
    }
}

/// Num PC que destravou, o som de vários segundos chega de uma vez. Isso não é ataque: o que
/// passa do limite é jogado fora, e a pessoa não perde a conexão. Quem não para perde.
#[tokio::test(flavor = "multi_thread")]
async fn rajada_de_quem_destravou_nao_expulsa() {
    let (ana, bad) = raw().await;
    let (conn, _send, _recv) = call(&ana, &bad, 7).await;
    let burst = async |seqs: std::ops::Range<u32>| {
        for seq in seqs {
            let voice = packet::sound(SoundTrack::Voice, 1, seq, &say(0, b"x"));
            if conn.send_datagram_wait(voice).await.is_err() {
                return;
            }
            // Sem deixar a fila de quem recebe estourar: aí nem chegariam.
            if seq % 50 == 0 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        }
    };
    burst(0..1_000).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(conn.close_reason().is_none(), "{:?}", conn.close_reason());
    assert!(ana.downs().is_empty());
    burst(1_000..30_000).await;
    wait("a Ana cortar", PATIENCE, || !ana.downs().is_empty()).await;
    assert_eq!(ana.downs(), [Down::Failed(LinkFailure::BadData)]);
}

/// Religar a câmera com a tela passando mostra imagem logo.
#[tokio::test(flavor = "multi_thread")]
async fn a_camera_religada_ao_lado_da_tela_aparece_logo() {
    let _alone = MEASURING.lock().await;
    for (mbps, screen_bps, camera_bps) in [(10, 4_000_000, 1_000_000), (2, 1_000_000, 300_000)] {
        let road = home(mbps, 0.0);
        let (ana, beto, net) = far_pair(Timing::default(), road, road).await;
        let (ana, beto) = (Arc::new(ana), Arc::new(beto));
        for track in [VideoTrack::Camera, VideoTrack::Screen] {
            beto.media.watch(&ana.id(), track, true).unwrap();
        }
        let fake = |bps, key_times| Fake {
            fps: 30,
            bps,
            key_times,
            layer: Layer::Good,
        };
        ana.media.start(SCREEN);
        let screen = tokio::spawn(fake(screen_bps, 8).run(ana.clone(), Instant::now()));
        tokio::time::sleep(Duration::from_secs(4)).await;
        let images = beto.media.video();
        let mut took = Vec::new();
        for _ in 0..3 {
            while images.try_next().unwrap().is_some() {}
            let start = Instant::now();
            ana.media.start(Track::Video(VideoTrack::Camera));
            let camera = fake(camera_bps, 8).run_on(VideoTrack::Camera, ana.clone(), start);
            let camera = tokio::spawn(camera);
            wait("a câmera aparecer", Duration::from_secs(20), || {
                std::iter::from_fn(|| images.try_next().unwrap())
                    .any(|frame| frame.track == VideoTrack::Camera)
            })
            .await;
            took.push(start.elapsed().as_millis());
            tokio::time::sleep(Duration::from_secs(2)).await;
            camera.abort();
            ana.media.stop(Track::Video(VideoTrack::Camera));
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        screen.abort();
        drop(net);
        println!("câmera ao lado da tela em {mbps} Mbps: primeira imagem em {took:?} ms");
        assert!(took.iter().all(|ms| *ms < 1_500), "{took:?}");
    }
}

/// Um jogo abre ao lado e ocupa o processador inteiro. A internet continua boa: o vídeo pode
/// piorar, mas volta sozinho quando a carga acaba, e a voz não fica atrasada.
async fn busy_pc(relayed: bool) {
    const BUSY: std::ops::Range<u64> = 8..18;
    const SECS: u64 = 48;
    const LOAD: usize = 10;
    let _alone = MEASURING.lock().await;
    let relay = Relay::open(Limits {
        bps: 10_000_000,
        delay: Duration::from_millis(30),
    });
    let road = home(10, 0.0);
    let (ana, beto, net) = if relayed {
        let (ana, beto) = relayed_pair(&relay, V6).await;
        (ana, beto, None)
    } else {
        let (ana, beto, net) = far_pair(Timing::default(), road, road).await;
        (ana, beto, Some(net))
    };
    let (ana, beto) = (Arc::new(ana), Arc::new(beto));
    let start = Instant::now();
    let load = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(BUSY.start));
        let cores = std::thread::available_parallelism().map_or(8, |n| n.get());
        let spin = move || {
            while start.elapsed() < Duration::from_secs(BUSY.end) {
                std::hint::spin_loop();
            }
        };
        let threads: Vec<_> = (0..cores * LOAD)
            .map(|_| std::thread::spawn(spin))
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
    });
    let band = async {
        let mut line = Vec::new();
        while start.elapsed() < Duration::from_secs(SECS) {
            let link = ana.link(&beto);
            line.push(link.and_then(|l| l.bandwidth_bps).unwrap_or(0));
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        line
    };
    let measure = measure_pair(ana.clone(), beto.clone(), Some(4_000_000), true, SECS);
    let (m, line) = tokio::join!(measure, band);
    load.join().unwrap();
    drop(net);
    let before = line[..BUSY.start as usize].iter().copied().max().unwrap();
    let after = &line[BUSY.end as usize..];
    let lowest = line[BUSY.start as usize..].iter().min().unwrap();
    // A tela pede 4 Mbps: com 3 já dá uma imagem boa.
    let back = after.iter().position(|bps| *bps >= before.min(3_000_000));
    let voice = m.after((BUSY.end + 2) as f64, 0.95);
    println!(
        "| PC cheio por 10 s | {} | banda antes {:.1}, no fundo {:.2} Mbps, de volta em {back:?} s | voz p95 {:.0} ms na conversa toda, {voice:.0} depois da carga, máx {:.0} |",
        if relayed { "intermediário" } else { "direto" },
        before as f64 / 1e6,
        *lowest as f64 / 1e6,
        m.at(0.95),
        m.at(1.0),
    );
    assert!(back.is_some_and(|secs| secs <= 25), "{line:?}");
    assert!(voice < 100.0, "{voice:.0} ms");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "ocupa o processador inteiro e estraga as medidas dos outros: rode sozinho"]
async fn o_pc_cheio_nao_deixa_o_video_no_fundo() {
    for relayed in [false, true] {
        busy_pc(relayed).await;
    }
}

/// Com um jogo ao lado, o atraso do Windows não pode parecer fila e parar o vídeo.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "demora minutos e mostra números"]
async fn bancada_com_o_pc_ocupado() {
    let cores = std::thread::available_parallelism().map_or(8, |n| n.get());
    for busy in [0, cores, cores * 2] {
        for relayed in [false, true] {
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            for _ in 0..busy {
                let stop = stop.clone();
                std::thread::spawn(move || {
                    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                        std::hint::spin_loop();
                    }
                });
            }
            let m = if relayed {
                let relay = Relay::open(Limits {
                    bps: 10_000_000,
                    delay: Duration::from_millis(30),
                });
                let (ana, beto) = relayed_pair(&relay, V6).await;
                measure_pair(ana, beto, Some(20_000_000), true, 15).await
            } else {
                measure(
                    transport_config(),
                    home(10, 0.0),
                    Some(20_000_000),
                    true,
                    15,
                )
                .await
            };
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            println!(
                "| {busy} threads cheias de {cores} núcleos | {} | voz p50 {:.0}, p95 {:.0}, máx {:.0} ms | tela {:.1} Mbps, trava {:.1} s |",
                if relayed { "intermediário" } else { "direto" },
                m.at(0.5),
                m.at(0.95),
                m.at(1.0),
                m.video_bps / 1e6,
                m.freeze
            );
        }
    }
}

/// O BBR3 não passava nesta: depois de 60 s só de voz o vídeo ficava em 0,1 Mbps.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "demora minutos e mostra números"]
async fn bancada_da_tela_depois_de_muita_voz() {
    let road = home(10, 0.0);
    let (ana, beto, _net) = far_pair(Timing::default(), road, road).await;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        ana.say("oi");
        beto.say("oi");
        ana.hear();
        beto.hear();
        assert_eq!(ana.link(&beto).unwrap().bandwidth_bps, None);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let m = measure_pair(ana, beto, Some(20_000_000), true, 15).await;
    println!(
        "| 60 s de voz e a tela liga | p95 {:.0} ms | tela {:.1} Mbps |",
        m.at(0.95),
        m.video_bps / 1e6
    );
    assert!(m.video_bps > 2e6);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_banda_so_aparece_com_video_passando() {
    let (ana, beto) = pair(quick()).await;
    let band = || ana.link(&beto).unwrap().bandwidth_bps;
    let theirs = || beto.link(&ana).unwrap();
    assert_eq!(theirs().jitter_ms, None);
    let start = Instant::now();
    for _ in 0..100 {
        let now = start.elapsed().as_micros() as u64;
        let voice = say(now, b"oi");
        ana.media.send_sound(SoundTrack::Voice, voice).unwrap();
        assert_eq!(band(), None);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // Daqui não sai: a variação é só a dos 20 ms do teste.
    assert!(theirs().jitter_ms.unwrap() < 20, "{:?}", theirs());
    assert!(theirs().same_network);
    let ana = Arc::new(ana);
    ana.media.start(SCREEN);
    beto.media
        .watch(&ana.id(), VideoTrack::Screen, true)
        .unwrap();
    let fake = Fake {
        fps: 30,
        bps: 300_000,
        key_times: 5,
        layer: Layer::Good,
    };
    let sending = tokio::spawn(fake.run(ana.clone(), Instant::now()));
    let link = || ana.link(&beto).unwrap().bandwidth_bps;
    wait("medir", Duration::from_secs(3), || link().is_some()).await;
    // Sem vídeo, a última medida fica como está.
    sending.abort();
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let last = link();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(last.is_some());
    assert_eq!(link(), last);
}

/// Cada lado percebe a queda numa hora. O que vem depois não pode repetir a sequência.
#[tokio::test(flavor = "multi_thread")]
async fn conexao_nova_comeca_outra_epoca() {
    for (dead_ana, dead_beto) in [(1_500, 20_000), (20_000, 1_500)] {
        let [a, b] = keys();
        let timing = |dead| Timing {
            dead: Duration::from_millis(dead),
            ..quick()
        };
        let ana = Pc::open(a, V4, timing(dead_ana)).await;
        let beto = Pc::open(b, V6, timing(dead_beto)).await;
        let net = Net::open(ana.addr(), beto.addr(), Road::GOOD, Road::GOOD);
        ana.finds(&beto.endpoint, net.for_v4);
        beto.finds(&ana.endpoint, net.for_v6);
        together(&ana, &beto).await;
        let (from, to) = if dead_ana < dead_beto {
            (ana, beto)
        } else {
            (beto, ana)
        };
        let from = Arc::new(from);
        from.media.start(SCREEN);
        to.media
            .watch(&from.id(), VideoTrack::Screen, true)
            .unwrap();
        let fake = Fake {
            fps: 30,
            bps: 500_000,
            key_times: 5,
            layer: Layer::Good,
        };
        tokio::spawn(fake.run(from.clone(), Instant::now()));
        let mut frames = Vec::new();
        let mut sound: Vec<SoundPacket> = Vec::new();
        let start = Instant::now();
        let (mut cut, mut back) = (false, false);
        while start.elapsed() < Duration::from_secs(8) {
            from.say("oi");
            drain_video(&to, &mut frames);
            sound.extend(to.hear());
            let at = start.elapsed().as_secs_f64();
            if at > 2.0 && !cut {
                cut = true;
                net.both(|road| road.cut = true);
            }
            if at > 4.0 && !back {
                back = true;
                net.both(|road| road.cut = false);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        check_playable(&frames);
        let epochs = |all: Vec<u16>| {
            let mut all = all;
            all.dedup();
            all
        };
        let video = epochs(frames.iter().map(|f| f.epoch).collect());
        let heard = epochs(sound.iter().map(|p| p.epoch).collect());
        assert_eq!((video.len(), heard.len()), (2, 2), "{video:?} {heard:?}");
        for two in sound.windows(2) {
            assert!(two[0].epoch != two[1].epoch || two[0].seq < two[1].seq);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn o_som_da_tela_so_vai_com_a_tela() {
    let (ana, beto) = pair(quick()).await;
    ana.media.start(Track::Sound(SoundTrack::Screen));
    ana.media.start(SCREEN);
    beto.media
        .watch(&ana.id(), VideoTrack::Screen, true)
        .unwrap();
    let arrived = async || {
        tokio::time::sleep(Duration::from_millis(400)).await;
        beto.hear();
        for _ in 0..10 {
            let packet = say(0, b"som da tela");
            ana.media.send_sound(SoundTrack::Screen, packet).unwrap();
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        let heard = beto.hear();
        heard
            .iter()
            .filter(|p| p.track == SoundTrack::Screen)
            .count()
    };
    let screen = VideoTrack::Screen;
    assert_eq!(arrived().await, 10);
    ana.media.stop(SCREEN);
    assert_eq!(arrived().await, 0, "tela parada");
    ana.media.start(SCREEN);
    assert_eq!(arrived().await, 10);
    ana.media.serve(&beto.id(), screen, None).unwrap();
    assert_eq!(arrived().await, 0, "sem versão escolhida");
    ana.media
        .serve(&beto.id(), screen, Some(Layer::Light))
        .unwrap();
    ana.media.serve_sound(&beto.id(), false).unwrap();
    assert_eq!(arrived().await, 0, "som desligado pra ele");
    ana.media.serve_sound(&beto.id(), true).unwrap();
    assert_eq!(arrived().await, 10);
    beto.media.watch(&ana.id(), screen, false).unwrap();
    assert_eq!(arrived().await, 0, "deixou de assistir");
}

type Raw = (
    iroh::endpoint::Connection,
    iroh::endpoint::SendStream,
    iroh::endpoint::RecvStream,
);

/// Alguém do canal que não é o app: o teste manda o que quiser por ele.
async fn raw() -> (Pc, Endpoint) {
    let [a, c] = keys();
    let ana = Pc::open(a, V4, quick()).await;
    let (bad, lookup) = endpoint(c, V4, transport_config(), None).await;
    lookup.add_endpoint_info(EndpointAddr::new(ana.endpoint.id()).with_ip_addr(ana.addr()));
    ana.see(&bad.id().to_z32(), true, Some("geral"));
    ana.enter(Some("geral"));
    (ana, bad)
}

async fn call(ana: &Pc, bad: &Endpoint, run: u32) -> Raw {
    let conn = bad.connect(ana.endpoint.id(), ALPN).await.unwrap();
    let (mut send, mut recv) = conn.open_bi().await.unwrap();
    let abilities = vec![(2, run)];
    control::write(&mut send, &Control::Hello(Hello { abilities }))
        .await
        .unwrap();
    for _ in 0..2 {
        control::read(&mut recv).await.unwrap();
    }
    (conn, send, recv)
}

#[tokio::test(flavor = "multi_thread")]
async fn som_da_tela_que_ninguem_pediu_nao_entra() {
    let (ana, bad) = raw().await;
    let (conn, _send, _recv) = call(&ana, &bad, 7).await;
    ana.hear();
    for seq in 0..10 {
        for track in [SoundTrack::Voice, SoundTrack::Screen] {
            let bytes = packet::sound(track, 1, seq, &say(0, b"x"));
            conn.send_datagram_wait(bytes).await.unwrap();
        }
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let tracks: Vec<_> = ana.hear().iter().map(|p| p.track).collect();
    assert_eq!(tracks, [SoundTrack::Voice; 10]);
}

/// Uma versão futura pode ter trilhas que esta não conhece.
#[tokio::test(flavor = "multi_thread")]
async fn trilha_de_video_desconhecida_nao_derruba() {
    let (ana, bad) = raw().await;
    let (conn, _send, _recv) = call(&ana, &bad, 7).await;
    // São mais que os 100 estragos perdoados.
    for _ in 0..150 {
        let mut stream = conn.open_uni().await.unwrap();
        let mut bytes = [1u8; 100];
        bytes[0] = (VERSION as u8) << 4 | 9;
        let _ = stream.write_all(&bytes).await;
        let _ = tokio::time::timeout(Duration::from_secs(2), stream.stopped()).await;
        conn.send_datagram_wait(packet::probe(1)).await.unwrap();
    }
    assert!(conn.close_reason().is_none(), "{:?}", conn.close_reason());
    assert!(ana.downs().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn depois_de_sair_nada_mais_e_entregue() {
    let (ana, beto) = pair(quick()).await;
    both_hear(&ana, &beto).await;
    for _ in 0..10 {
        ana.say("antes");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    beto.enter(None);
    for _ in 0..10 {
        ana.say("depois");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(beto.downs(), [Down::Left]);
    assert_eq!(beto.hear().len(), 0);
}

/// Abre tudo o que der e enche. Devolve quantos streams abriram e quantos bytes saíram.
async fn fill(conn: &iroh::endpoint::Connection, both_ways: bool) -> (usize, u64) {
    let before = conn.stats().udp_tx.bytes;
    let mut open = Vec::new();
    let mut answers = Vec::new();
    let chunk = vec![1u8; 1_000_000];
    let limit = Duration::from_millis(500);
    for _ in 0..100 {
        let stream = if both_ways {
            let opened = tokio::time::timeout(limit, conn.open_bi()).await;
            opened.map(|r| {
                r.map(|(send, recv)| {
                    answers.push(recv);
                    send
                })
            })
        } else {
            tokio::time::timeout(limit, conn.open_uni()).await
        };
        let Ok(Ok(mut stream)) = stream else { break };
        let _ = tokio::time::timeout(limit, stream.write_all(&chunk)).await;
        open.push(stream);
    }
    (open.len(), conn.stats().udp_tx.bytes - before)
}

#[tokio::test(flavor = "multi_thread")]
async fn quem_enche_a_memoria_nao_consegue() {
    // Um estranho, que nem é do grupo, enquanto espera a presença.
    let ana = Pc::open(SecretKey::generate(), V4, Timing::default()).await;
    ana.enter(Some("geral"));
    let (stranger, lookup) = endpoint(SecretKey::generate(), V4, transport_config(), None).await;
    lookup.add_endpoint_info(EndpointAddr::new(ana.endpoint.id()).with_ip_addr(ana.addr()));
    let conn = stranger.connect(ana.endpoint.id(), ALPN).await.unwrap();
    let (streams, bytes) = fill(&conn, false).await;
    println!("estranho: {streams} streams, {} KB", bytes / 1000);
    assert!(streams <= 8 && bytes < 300_000);

    // Alguém do canal, com streams que o protocolo não usa.
    let (ana, bad) = raw().await;
    let (conn, _send, _recv) = call(&ana, &bad, 7).await;
    let (streams, bytes) = fill(&conn, true).await;
    println!("do canal: {streams} streams, {} KB", bytes / 1000);
    assert!(streams <= 2 && bytes < 3_500_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mesma_identidade_em_dois_pcs_nao_fica_trocando() {
    let [a, b] = keys();
    for (twin, other) in [(a.clone(), b.clone()), (b, a)] {
        let first = Pc::open(twin.clone(), V4, quick()).await;
        let second = Pc::open(twin, V4, quick()).await;
        let friend = Pc::open(other, V4, quick()).await;
        meet(&first, &friend);
        second.finds(&friend.endpoint, friend.addr());
        together(&first, &friend).await;
        second.see(&friend.id(), true, Some("geral"));
        second.enter(Some("geral"));
        let refused = LinkState::Failed(LinkFailure::OpenElsewhere);
        wait("avisar um dos dois", PATIENCE, || {
            [&first, &second]
                .iter()
                .any(|twin| state(twin, &friend) == Some(refused))
        })
        .await;
        tokio::time::sleep(Duration::from_secs(6)).await;
        let ups = friend.count(|e| matches!(e, MediaEvent::Up { .. }));
        println!("com a identidade em dois PCs: {ups} conexões em 6 s ou mais");
        assert!(ups <= 3, "{ups}");
        assert!(friend.count(|e| matches!(e, MediaEvent::OpenTwice { .. })) >= 1);
        let up = [&first, &second]
            .iter()
            .filter(|t| t.is_up(&friend))
            .count();
        assert_eq!(up, 1, "a conversa tem que seguir com um deles");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn tentar_de_novo_com_a_ligacao_de_pe_faz_outra() {
    let (ana, beto) = pair(quick()).await;
    for (me, other) in [(&ana, &beto), (&beto, &ana)] {
        both_hear(&ana, &beto).await;
        let before = secret(me, other);
        me.media.retry(&other.id()).unwrap();
        wait("ligar de novo", Duration::from_secs(3), || {
            let now = secret(me, other);
            now.is_some() && now != before
        })
        .await;
        assert_eq!(me.downs().last(), Some(&Down::Failed(LinkFailure::Retried)));
    }
    both_hear(&ana, &beto).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn imagem_que_nao_abre_so_derruba_quem_insiste() {
    let (ana, beto) = pair(quick()).await;
    for _ in 0..10 {
        ana.media.report_bad(&beto.id()).unwrap();
    }
    both_hear(&ana, &beto).await;
    assert!(!blamed(&ana));
    for _ in 0..40 {
        ana.media.report_bad(&beto.id()).unwrap();
    }
    wait("cortar", PATIENCE, || blamed(&ana)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_versao_escolhida_vale_pra_quem_sai_e_volta() {
    let (ana, beto) = pair(quick()).await;
    ana.media
        .serve(&beto.id(), VideoTrack::Screen, Some(Layer::Light))
        .unwrap();
    ana.media.start(SCREEN);
    beto.enter(None);
    ana.see(&beto.id(), true, None);
    wait("sair", PATIENCE, || ana.link(&beto).is_none()).await;
    ana.see(&beto.id(), true, Some("geral"));
    beto.enter(Some("geral"));
    wait("voltar", PATIENCE, || ana.is_up(&beto) && beto.is_up(&ana)).await;
    beto.media
        .watch(&ana.id(), VideoTrack::Screen, true)
        .unwrap();
    let asks = |layer| {
        ana.count(|e| {
            *e == MediaEvent::NeedKeyframe {
                track: VideoTrack::Screen,
                layer,
            }
        })
    };
    // E quem pede quadro-chave só mexe com a versão que recebe.
    wait("pedir a leve", PATIENCE, || asks(Layer::Light) > 0).await;
    for _ in 0..5 {
        beto.media
            .ask_keyframe(&ana.id(), VideoTrack::Screen)
            .unwrap();
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    assert_eq!(asks(Layer::Good), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn fechar_o_app_nao_vira_precisa_atualizar() {
    let (ana, beto) = pair(quick()).await;
    let news = ana.count(|e| matches!(e, MediaEvent::Link(_)));
    for _ in 0..100 {
        beto.say("oi");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // Com tudo igual o app não é acordado: os números ele pergunta.
    assert_eq!(ana.count(|e| matches!(e, MediaEvent::Link(_))), news);
    beto.media.close();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        assert_ne!(state(&ana, &beto), Some(LinkState::NeedsUpdate));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(ana.downs(), [Down::Left]);
}

/// Um soluço do caminho direto não deixa a conversa presa no intermediário.
#[tokio::test(flavor = "multi_thread")]
async fn depois_de_um_soluco_a_conversa_volta_pro_direto() {
    let (ana, beto, net, _relay) = two_ways(true).await;
    let took = direct_dies(&ana, &beto, &net).await;
    // Com menos de 5 s mudo o iroh volta sozinho; com 10 s, sem ligar de novo, levou 48 s.
    tokio::time::sleep(Duration::from_secs(10) - took).await;
    net.both(|road| road.cut = false);
    let start = Instant::now();
    wait("voltar ao direto", Duration::from_secs(20), || {
        state(&ana, &beto) == Some(LinkState::Direct)
            && state(&beto, &ana) == Some(LinkState::Direct)
    })
    .await;
    println!(
        "caiu em {took:?}, de volta ao direto em {:?}",
        start.elapsed()
    );
    both_hear(&ana, &beto).await;
    assert!(ana.downs().is_empty() && beto.downs().is_empty());
}

/// Depois de um soluço do caminho direto, quanto a conversa fica pelo intermediário.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "demora minutos e mostra números"]
async fn bancada_da_volta_pro_direto() {
    for secs in [1.0, 2.0, 4.0, 10.0, 25.0] {
        let (ana, beto, net, _relay) = two_ways(true).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        net.both(|road| road.cut = true);
        tokio::time::sleep(Duration::from_secs_f64(secs)).await;
        net.both(|road| road.cut = false);
        let start = Instant::now();
        let direct = || {
            state(&ana, &beto) == Some(LinkState::Direct)
                && state(&beto, &ana) == Some(LinkState::Direct)
        };
        // O estado leva até 1 s pra acompanhar o caminho.
        tokio::time::sleep(Duration::from_millis(1_500)).await;
        while !direct() && start.elapsed() < Duration::from_secs(90) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        println!(
            "| direto mudo por {secs} s | de volta ao direto em {:?} | quedas {:?} |",
            start.elapsed(),
            ana.downs()
        );
    }
}

/// Dois no intermediário, com firewall dos dois lados e o caminho direto mudo até `net` abrir.
async fn behind_walls(limits: Limits, config: [QuicTransportConfig; 2]) -> (Pc, Pc, Net, Relay) {
    let relay = Relay::open(limits);
    let [a, b] = keys();
    let [ours, theirs] = config;
    let timing = Timing::default();
    let ana = Pc::open_with(a, V4, timing, ours, Some(&relay)).await;
    let beto = Pc::open_with(b, V6, timing, theirs, Some(&relay)).await;
    ana.endpoint.online().await;
    beto.endpoint.online().await;
    let net = Net::open(ana.addr(), beto.addr(), Road::GOOD, Road::GOOD);
    net.raise_walls();
    for (me, other, at) in [(&ana, &beto, net.for_v4), (&beto, &ana, net.for_v6)] {
        // Como na internet: a busca pelo id só conta o intermediário.
        let addr = EndpointAddr::new(other.endpoint.id()).with_relay_url(relay.url());
        me.lookup.add_endpoint_info(addr);
        other.endpoint.add_external_addr(at).await;
    }
    (ana, beto, net, relay)
}

/// Com o intermediário longe, em quanto tempo o iroh acha o caminho direto, com a nossa
/// configuração e com a que vem nele.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "demora minutos e mostra números"]
async fn bancada_de_furar_o_firewall() {
    let far = Limits {
        bps: 2_000_000,
        delay: Duration::from_millis(145),
    };
    for loss in [0.0, 0.1, 0.3] {
        for (name, config) in [
            ("nossa", transport_config()),
            ("do iroh", QuicTransportConfig::default()),
        ] {
            let mut took = Vec::new();
            for _ in 0..4 {
                let (ana, beto, net, _relay) =
                    behind_walls(far, [config.clone(), config.clone()]).await;
                net.both(|road| road.loss = loss);
                net.both(|road| road.delay = Duration::from_millis(20));
                together(&ana, &beto).await;
                let start = Instant::now();
                let direct = || state(&ana, &beto) == Some(LinkState::Direct);
                while !direct() && start.elapsed() < Duration::from_secs(12) {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                took.push(direct().then(|| start.elapsed().as_millis()));
            }
            println!("| perda {loss} | configuração {name} | ms até o direto {took:?} |");
        }
    }
}

/// O caminho direto só passa a existir depois que a primeira tentativa do iroh já falhou, como
/// nas chamadas de 24/12/2026. Ele só tentaria de novo uma vez por minuto.
#[tokio::test(flavor = "multi_thread")]
async fn quem_nunca_foi_direto_tambem_continua_tentando() {
    let config = [transport_config(), transport_config()];
    let (ana, beto, net, _relay) = behind_walls(FREE, config).await;
    net.both(|road| road.cut = true);
    together(&ana, &beto).await;
    both_hear(&ana, &beto).await;
    let link = ana.link_now(&beto);
    // Nesse meio tempo o app já procurou duas vezes, e a voz nem sente.
    let (sent, heard) = chat(&ana, &beto, 14).await;
    println!("pelo intermediário, de {sent} pacotes de voz chegaram {heard:?}");
    assert!(
        heard.iter().all(|n| *n + sent / 100 >= sent),
        "{heard:?} de {sent}"
    );
    assert_eq!(state(&ana, &beto), Some(LinkState::Relayed));
    net.both(|road| road.cut = false);
    let start = Instant::now();
    wait("ir pro direto", Duration::from_secs(20), || {
        state(&ana, &beto) == Some(LinkState::Direct)
            && state(&beto, &ana) == Some(LinkState::Direct)
    })
    .await;
    println!(
        "o caminho abriu e a conversa foi direta em {:?}",
        start.elapsed()
    );
    both_hear(&ana, &beto).await;
    assert!(
        Arc::ptr_eq(&link, &ana.link_now(&beto)),
        "a conversa trocou de conexão"
    );
    assert!(ana.downs().is_empty() && beto.downs().is_empty());
}

/// Uma prova do caminho direto entre dois PCs que não se conhecem: `walls`, com um roteador de cada
/// lado; `both`, os dois batem. Devolve o que cada um registrou, e se algo chegou no segundo.
async fn try_direct(walls: bool, both: bool) -> (Trial, Option<Trial>, bool) {
    let [a, b] = keys();
    let (ana, beto) = tokio::join!(Pc::open(a, V4, quick()), Pc::open(b, V6, quick()));
    let net = Net::open(ana.addr(), beto.addr(), Road::GOOD, Road::GOOD);
    if walls {
        net.raise_walls();
    }
    let start = Instant::now();
    let knock = |me: &Pc, at| {
        let (endpoint, door) = (me.endpoint.clone(), me.leftovers.clone());
        async move { trial::run(endpoint, door, "ela", vec![at], false).await }
    };
    let (first, second) = (knock(&ana, net.for_v4), knock(&beto, net.for_v6));
    let second = async {
        if both {
            Some(second.await)
        } else {
            None
        }
    };
    let (first, second) = tokio::join!(first, second);
    let came = beto.leftovers.since(start);
    assert!(came.iter().all(|at| *at == net.for_v6), "{came:?}");
    (first, second, !came.is_empty())
}

/// O registro tem que dizer a verdade sobre o caminho direto: fechado, aberto, e o que chegou.
#[tokio::test(flavor = "multi_thread")]
async fn bater_direto_diz_se_a_pessoa_atendeu_e_o_que_chegou_dela() {
    let answered = |t: Trial| t.v4.or(t.v6).unwrap();
    let (closed, agreed, open) = tokio::join!(
        try_direct(true, false),
        try_direct(true, true),
        try_direct(false, false),
    );
    // Só um bate, e o roteador do outro não deixa entrar.
    assert!(!answered(closed.0) && !closed.2, "{closed:?}");
    assert_eq!(closed.0.arrived, Arrived::Nothing);
    // Os dois batem: cada um abre a própria porta, e os dois se ouvem.
    for trial in [agreed.0, agreed.1.unwrap()] {
        assert!(answered(trial), "{agreed:?}");
        assert_eq!(trial.arrived, Arrived::SamePort, "{agreed:?}");
    }
    // Sem roteador no caminho, basta um.
    assert!(answered(open.0) && open.2, "{open:?}");
}

/// Quem tem o roteador que estranha quem bate antes de ser chamado, e quem abriu o app por último.
#[derive(Debug, Clone, Copy)]
struct Strange {
    /// O roteador é o do lado IPv6, o de quem atende.
    on_v6: bool,
    late_v6: bool,
    /// Por quanto tempo ele estranha.
    lasts: Duration,
    /// Quem chega já sabe o próprio endereço público quando liga pro outro.
    ready: bool,
    timing: Timing,
    limit: Duration,
}

/// Em quanto tempo os dois vão direto, sem a conversa cair. `None`: não foram até o limite.
async fn past_strange_router(case: Strange) -> Option<Duration> {
    // Como o daquela chamada, longe: uns 235 ms de ida e volta.
    let relay = Relay::open(Limits {
        delay: Duration::from_millis(115),
        ..FREE
    });
    let [a, b] = keys();
    let open = |key, bind| {
        let config = transport_config();
        Pc::open_with(key, bind, case.timing, config, Some(&relay))
    };
    let (ana, beto) = (open(a, V4).await, open(b, V6).await);
    ana.endpoint.online().await;
    beto.endpoint.online().await;
    let net = Net::open(ana.addr(), beto.addr(), Road::GOOD, Road::GOOD);
    net.raise_walls();
    net.hold_grudge(case.on_v6, case.lasts);
    for (me, other) in [(&ana, &beto), (&beto, &ana)] {
        let addr = EndpointAddr::new(other.endpoint.id()).with_relay_url(relay.url());
        me.lookup.add_endpoint_info(addr);
    }
    // Cada um anuncia o endereço por onde o outro chega nele.
    let (old, new, at_old, at_new) = if case.late_v6 {
        (&ana, &beto, net.for_v6, net.for_v4)
    } else {
        (&beto, &ana, net.for_v4, net.for_v6)
    };
    old.endpoint.add_external_addr(at_old).await;
    if case.ready {
        new.endpoint.add_external_addr(at_new).await;
    }
    let start = Instant::now();
    // A conversa do grupo, que quem chega abre e fica de pé.
    let group = new.endpoint.connect(old.endpoint.id(), GROUP).await;
    let _group = group.unwrap();
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    new.endpoint.add_external_addr(at_new).await;
    together(&ana, &beto).await;
    let direct = || {
        state(&ana, &beto) == Some(LinkState::Direct)
            && state(&beto, &ana) == Some(LinkState::Direct)
    };
    while !direct() {
        if start.elapsed() > case.limit {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let took = start.elapsed();
    both_hear(&ana, &beto).await;
    assert!(ana.downs().is_empty() && beto.downs().is_empty());
    Some(took)
}

/// O roteador de um lado estranha quem bate antes de ser chamado, como na chamada de 27/12/2026: quem
/// acabou de abrir o app batia primeiro, e os dois ficavam no intermediário.
#[tokio::test(flavor = "multi_thread")]
async fn com_um_roteador_que_estranha_quem_bate_primeiro_ainda_vao_direto() {
    let timing = Timing {
        detour: Duration::from_secs(1),
        calm: Duration::from_secs(11),
        ..Timing::default()
    };
    let case = |on_v6: bool, ready| Strange {
        on_v6,
        late_v6: !on_v6,
        lasts: Duration::from_secs(6),
        ready,
        timing,
        limit: Duration::from_secs(90),
    };
    let (caller, called, first, second) = tokio::join!(
        past_strange_router(case(false, false)),
        past_strange_router(case(true, false)),
        past_strange_router(case(false, true)),
        past_strange_router(case(true, true)),
    );
    println!("sem saber o endereço {caller:?} e {called:?} | sabendo {first:?} e {second:?}");
    assert!(caller.is_some() && called.is_some());
    // Quem espera saber o próprio endereço antes de ligar nem passa por isso.
    for took in [first, second] {
        assert!(took.is_some_and(|took| took < Duration::from_secs(5)));
    }
}

/// Os roteadores de verdade estranham por até 35 s.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "demora minutos e mostra números"]
async fn bancada_do_roteador_que_estranha_quem_bate_primeiro() {
    let case = |on_v6, ready| Strange {
        on_v6,
        // Bate primeiro quem acabou de abrir o app: o roteador é o do outro.
        late_v6: !on_v6,
        lasts: Duration::from_secs(35),
        ready,
        timing: Timing::default(),
        limit: Duration::from_secs(420),
    };
    let four = |on_v6, ready| async move {
        let one = || past_strange_router(case(on_v6, ready));
        let all = tokio::join!(one(), one(), one(), one());
        println!(
            "| roteador de quem liga: {} | sabe o endereço: {ready} | {all:?} |",
            !on_v6
        );
    };
    tokio::join!(
        four(false, false),
        four(true, false),
        four(false, true),
        four(true, true)
    );
}

/// Sem ajuda, em quanto tempo o iroh volta a procurar, conforme o caminho demora a existir.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "demora minutos e mostra números"]
async fn bancada_do_caminho_que_abre_depois() {
    let runs = [4, 8, 14, 25].map(|secs| async move {
        let config = [transport_config(), transport_config()];
        let (ana, beto, net, _relay) = behind_walls(FREE, config).await;
        net.both(|road| road.cut = true);
        together(&ana, &beto).await;
        tokio::time::sleep(Duration::from_secs(secs)).await;
        net.both(|road| road.cut = false);
        let start = Instant::now();
        let direct = || state(&ana, &beto) == Some(LinkState::Direct);
        while !direct() && start.elapsed() < Duration::from_secs(90) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let tries = ana.endpoint.metrics().socket.holepunch_attempts.get();
        println!(
            "| abriu aos {secs} s | direto {:?} depois: {} | procuras do iroh {tries} |",
            start.elapsed(),
            direct()
        );
    });
    let mut all = tokio::task::JoinSet::new();
    for run in runs {
        all.spawn(run);
    }
    while let Some(done) = all.join_next().await {
        done.unwrap();
    }
}

/// Os dois falam o tempo todo. Devolve quantos pacotes cada um mandou e quantos cada um ouviu.
async fn chat(ana: &Pc, beto: &Pc, secs: u64) -> (usize, [usize; 2]) {
    let start = Instant::now();
    let (mut sent, mut heard) = (0, [0, 0]);
    while start.elapsed() < Duration::from_secs(secs) {
        ana.say("oi");
        beto.say("oi");
        sent += 1;
        tokio::time::sleep(Duration::from_millis(20)).await;
        heard[0] += ana.hear().len();
        heard[1] += beto.hear().len();
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    heard[0] += ana.hear().len();
    heard[1] += beto.hear().len();
    (sent, heard)
}

/// Liga 40 vezes pra alguém que demora a responder e desiste. As respostas chegam depois de a
/// ligação já ter sido esquecida. É o que o iroh faz com os servidores de reserva lentos.
async fn give_up_on_slow_calls(me: &Endpoint) -> (Net, Endpoint) {
    let [key] = keys();
    let (slow, _) = endpoint(key, V6, transport_config(), None).await;
    slow.set_alpns(vec![ALPN.to_vec()]);
    let answers = slow.clone();
    tokio::spawn(async move {
        while let Some(incoming) = answers.accept().await {
            tokio::spawn(async move { incoming.await.map(drop) });
        }
    });
    let net = Net::open(
        me.bound_sockets()[0],
        slow.bound_sockets()[0],
        Road::GOOD,
        Road::GOOD,
    );
    // Ele ouve; a resposta não chega.
    net.cut_ways(false, true);
    let mut calls = tokio::task::JoinSet::new();
    for _ in 0..4 {
        for _ in 0..10 {
            let (me, at) = (
                me.clone(),
                EndpointAddr::new(slow.id()).with_ip_addr(net.for_v4),
            );
            calls.spawn(async move { me.connect(at, ALPN).await.map(drop) });
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    // Desiste sem ele saber, e daí em diante as respostas repetidas chegam.
    net.cut_ways(true, false);
    calls.shutdown().await;
    (net, slow)
}

/// Prova de onde vem o "authentication failed" do registro.
#[tokio::test(flavor = "multi_thread")]
async fn resposta_que_chega_tarde_e_o_que_a_biblioteca_chama_de_authentication_failed() {
    let [key] = keys();
    let (me, _) = endpoint(key, V4, transport_config(), None).await;
    me.set_alpns(vec![ALPN.to_vec()]);
    let _slow = give_up_on_slow_calls(&me).await;
    let start = Instant::now();
    let mut seen = 0;
    while seen < 3 && start.elapsed() < Duration::from_secs(25) {
        let incoming = tokio::time::timeout(Duration::from_secs(1), me.accept()).await;
        let Ok(Some(incoming)) = incoming else {
            continue;
        };
        assert!(incoming.decrypt().is_none(), "ninguém ligou pra mim");
        let error = format!("{:#}", incoming.accept().unwrap_err());
        assert!(error.contains("authentication failed"), "{error}");
        seen += 1;
        println!("{:?}: {error}", start.elapsed());
    }
    assert!(seen > 0, "nenhuma resposta tardia chegou");
}

/// E que ela não atrapalha a voz de quem está conversando.
#[tokio::test(flavor = "multi_thread")]
async fn restos_de_ligacoes_nao_atrapalham_a_voz() {
    let (ana, beto) = pair(quick()).await;
    let _slow = give_up_on_slow_calls(&ana.endpoint).await;
    both_hear(&ana, &beto).await;
    let (sent, heard) = chat(&ana, &beto, 16).await;
    let leftovers = ana.leftovers.count(crate::door::From::Direct);
    println!("{leftovers} restos; de {sent} pacotes de voz, chegaram {heard:?}");
    assert!(leftovers > 0, "nenhuma resposta tardia chegou");
    assert!(
        heard.iter().all(|n| *n + sent / 100 >= sent),
        "{heard:?} de {sent}"
    );
    assert!(ana.downs().is_empty() && beto.downs().is_empty());
}

/// Na internet de verdade: um nó descartável, com chave nova e fora de qualquer grupo, conta de
/// onde vêm os restos.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "usa a internet"]
async fn de_onde_vem_os_restos_nesta_rede() {
    let me = Endpoint::builder(presets::N0)
        .clear_address_lookup()
        .transport_config(transport_config())
        .secret_key(SecretKey::generate())
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .unwrap();
    let mut servers = Vec::new();
    for relay in iroh::defaults::prod::default_relay_map().urls::<Vec<_>>() {
        let host = relay.host_str().unwrap().to_owned();
        servers.extend(
            tokio::net::lookup_host((host, 0))
                .await
                .into_iter()
                .flatten()
                .map(|at| at.ip()),
        );
    }
    println!("{} endereços de servidores de reserva", servers.len());
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(100) {
        let incoming = tokio::time::timeout(Duration::from_secs(1), me.accept()).await;
        let Ok(Some(incoming)) = incoming else {
            continue;
        };
        let from = crate::door::origin(&incoming);
        let known = match incoming.remote_addr() {
            iroh::endpoint::IncomingAddr::Ip(at) => servers.contains(&at.ip().to_canonical()),
            _ => false,
        };
        let error = incoming.accept().err().map(|error| format!("{error:#}"));
        println!(
            "{:>5.1} s | {from:?} | é um servidor de reserva: {known} | {error:?}",
            start.elapsed().as_secs_f32()
        );
    }
    let relay = me.addr().relay_urls().next().is_some();
    println!("servidor de reserva pronto: {relay}");
    me.close().await;
}

/// Uma pessoa ligada a cada uma das outras, que só se acham pelo intermediário. `first`: é ela quem
/// liga pros outros; senão, os outros é que ligam.
async fn only_relayed(
    mut keys: Vec<SecretKey>,
    first: bool,
    timing: Timing,
    relay: &Relay,
) -> (Pc, Vec<Pc>) {
    let mine = if first {
        Some(keys.remove(0))
    } else {
        keys.pop()
    };
    let ana = Pc::open_with(mine.unwrap(), V4, timing, transport_config(), Some(relay)).await;
    let mut all = Vec::new();
    for key in keys {
        all.push(Pc::open_with(key, V6, timing, transport_config(), Some(relay)).await);
    }
    for (n, pc) in all.iter().enumerate() {
        for (me, other) in [(&ana, pc), (pc, &ana)] {
            let at = EndpointAddr::new(other.endpoint.id()).with_relay_url(relay.url());
            me.lookup.add_endpoint_info(at);
            me.see(&other.id(), true, Some("geral"));
        }
        // Os outros se veem na lista, mas aqui só conta a conversa com ela.
        for (_, other) in all.iter().enumerate().filter(|(m, _)| *m != n) {
            pc.see(&other.id(), true, Some("geral"));
        }
    }
    for me in all.iter().chain([&ana]) {
        me.enter(Some("geral"));
        me.media.start(Track::Sound(SoundTrack::Voice));
    }
    wait("todos conectarem", PATIENCE, || {
        all.iter().all(|pc| pc.is_up(&ana) && ana.is_up(pc))
    })
    .await;
    (ana, all)
}

/// Uma pessoa com sete outras, todas pelo intermediário e com o canal dela quase cheio só de voz.
/// Devolve a pior voz de cada segundo, em ms: a que sai dela e a que chega nela. `first`: é ela quem
/// liga pros outros; senão, os outros é que ligam.
async fn full_channel(first: bool, detour: Duration, secs: usize) -> [Vec<u64>; 2] {
    let _alone = MEASURING.lock().await;
    let relay = Relay::open(Limits {
        bps: 800_000,
        delay: Duration::from_millis(30),
    });
    let timing = Timing {
        detour,
        ..Timing::default()
    };
    let (ana, all) = only_relayed(keys::<8>().into(), first, timing, &relay).await;
    let clock = Instant::now();
    let mut worst = [vec![0; secs], vec![0; secs]];
    let mut ticker = tokio::time::interval(Duration::from_millis(20));
    while clock.elapsed() < Duration::from_secs(secs as u64) {
        ticker.tick().await;
        let now = clock.elapsed().as_micros() as u64;
        for pc in all.iter().chain([&ana]) {
            let _ = pc.media.send_sound(SoundTrack::Voice, say(now, &[1; 100]));
        }
        let now = clock.elapsed().as_micros() as u64;
        let mut note = |way: usize, packets: Vec<SoundPacket>| {
            for packet in packets {
                let at = (packet.time_us / 1_000_000) as usize;
                let late = now.saturating_sub(packet.time_us) / 1_000;
                if let Some(worst) = worst[way].get_mut(at) {
                    *worst = late.max(*worst);
                }
            }
        };
        for pc in &all {
            note(0, pc.hear());
        }
        note(1, ana.hear());
    }
    worst
}

/// Quanto a procura do caminho direto atrasa a voz com o canal cheio.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "demora minutos e mostra números"]
async fn bancada_da_procura_com_o_canal_cheio() {
    for first in [true, false] {
        for (name, detour) in [
            ("sem procura", Duration::from_secs(3_600)),
            ("com procura", Timing::default().detour),
        ] {
            let [out, back] = full_channel(first, detour, 45).await;
            println!("| liga: {first} | {name} | sai {out:?} | chega {back:?} |");
        }
    }
}

/// Com o canal cheio só de voz, procurar com todos de uma vez atrasava a voz meio segundo. Vale pra
/// quem procura e pra quem é procurado por todos.
#[tokio::test(flavor = "multi_thread")]
async fn procurar_o_caminho_direto_nao_atrasa_a_voz_com_o_canal_cheio() {
    for first in [true, false] {
        let [out, back] = full_channel(first, Timing::default().detour, 20).await;
        println!("liga: {first} | sai {out:?} | chega {back:?}");
        // Os primeiros segundos são de quando todos entram.
        let worst = out.iter().chain(&back[..]).max().unwrap();
        let after = out[4..].iter().chain(&back[4..]).max().unwrap();
        assert!(*after < 250, "{after} ms, e {worst} ao entrar");
    }
}

/// Uma pessoa por vez, com espaço entre elas, esperando cada vez mais, sem esquecer ninguém.
#[tokio::test(flavor = "multi_thread")]
async fn as_procuras_com_varias_pessoas_tem_limite_e_nao_se_juntam() {
    let relay = Relay::open(FREE);
    let timing = Timing {
        detour: Duration::from_millis(100),
        between: Duration::from_millis(300),
        seeking: Duration::from_millis(100),
        calm: Duration::from_millis(400),
        ..Timing::default()
    };
    let (ana, all) = only_relayed(keys::<4>().into(), true, timing, &relay).await;
    tokio::time::sleep(Duration::from_secs(16)).await;
    let searches = ana.media.shared.searches.lock().unwrap().clone();
    for two in searches.windows(2) {
        let ((_, before, end), (_, start, _)) = (two[0], two[1]);
        assert!(end.unwrap() <= start, "duas ao mesmo tempo");
        assert!(start - before >= timing.between, "uma colada na outra");
    }
    for pc in &all {
        let mine = searches
            .iter()
            .filter(|(who, ..)| who == pc.endpoint.id().as_bytes());
        let mine: Vec<_> = mine.collect();
        assert!(
            (4..=6).contains(&mine.len()),
            "{} de {}",
            mine.len(),
            searches.len()
        );
        for (n, two) in mine.windows(2).enumerate() {
            let rest = two[1].1 - two[0].2.unwrap();
            assert!(
                rest >= [timing.detour * 2, timing.calm * (1 << n.saturating_sub(1))][n.min(1)],
                "a {}ª esperou {rest:?}",
                n + 2
            );
        }
    }
    assert!(ana.downs().is_empty());
}

/// Quem sai do canal no meio da procura não leva a vez dos outros.
#[tokio::test(flavor = "multi_thread")]
async fn quem_sai_no_meio_da_procura_passa_a_vez() {
    let relay = Relay::open(FREE);
    let timing = Timing {
        detour: Duration::from_millis(100),
        between: Duration::from_millis(200),
        seeking: Duration::from_secs(60),
        ..Timing::default()
    };
    let (ana, _all) = only_relayed(keys::<4>().into(), true, timing, &relay).await;
    let searches = || ana.media.shared.searches.lock().unwrap().clone();
    for n in 0..3 {
        wait("procurar o próximo", Duration::from_secs(4), || {
            searches().len() == n + 1
        })
        .await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        let all = searches();
        assert!(all.len() == n + 1 && all[n].2.is_none(), "{all:?}");
        let who = iroh::PublicKey::from_bytes(&all[n].0).unwrap().to_z32();
        ana.see(&who, true, None);
    }
    wait("largar a última", Duration::from_secs(1), || {
        searches()[2].2.is_some()
    })
    .await;
}

/// O que aconteceu depois que a tela parada se mexeu.
#[derive(Debug, Default)]
struct Woke {
    /// Voz: atraso de 95 em 100, o pior, e por quanto tempo passou de 100 ms.
    p95: f64,
    worst: f64,
    slow_ms: usize,
    /// Quanto chegou de vídeo em cada segundo, em Mbps, e o maior tempo sem imagem.
    video: Vec<f64>,
    freeze: f64,
    /// A taxa pedida pelo app quando ela se mexeu.
    rate: u64,
}

const TOP: u64 = 4_500_000;

/// Quanto o app sobe por segundo: depois de um engasgo, e enquanto nada reclamou.
const GROW: f64 = 1.13;
const FAST: f64 = 1.5;

/// Meio minuto de tela quase parada, e de repente ela se mexe toda por `secs`.
async fn wake_the_screen(road: Road, secs: u64) -> Woke {
    show_the_screen(road, 30, 500_000, GROW, secs).await
}

/// A tela fica parada por `still` segundos e se mexe toda por `secs`, a partir da taxa `first`. O app
/// é imitado: sobe `grow` por segundo até a primeira fila e respeita a banda medida, como em
/// `budget.rs`.
async fn show_the_screen(road: Road, still: u64, first: u64, grow: f64, secs: u64) -> Woke {
    let _alone = MEASURING.lock().await;
    let back = Road {
        bps: 50_000_000,
        ..road
    };
    let (ana, beto, _net) = far_pair(Timing::default(), road, back).await;
    let (ana, beto) = (Arc::new(ana), Arc::new(beto));
    ana.media.start(Track::Video(VideoTrack::Screen));
    beto.media
        .watch(&ana.id(), VideoTrack::Screen, true)
        .unwrap();
    let clock = Instant::now();
    let since = move || clock.elapsed().as_micros() as u64;
    let speak = {
        let ana = ana.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_millis(20));
            loop {
                ticker.tick().await;
                let _ = ana
                    .media
                    .send_sound(SoundTrack::Voice, say(since(), &[1; 160]));
            }
        })
    };
    let rate = Arc::new(Mutex::new(first));
    let app = {
        let (ana, beto, rate) = (ana.clone(), beto.clone(), rate.clone());
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(1));
            let mut grow = grow;
            loop {
                ticker.tick().await;
                let Some(link) = ana.link(&beto) else {
                    continue;
                };
                let mut rate = rate.lock().unwrap();
                let queue = link.queue_ms.unwrap_or(0);
                let limit = link.bandwidth_bps.filter(|_| !link.bandwidth_is_floor);
                let now = *rate as f64;
                if queue >= 40 || limit.is_some_and(|bps| (bps as f64) < now * 0.8) {
                    grow = GROW;
                }
                *rate = match limit.map(|bps| bps as f64) {
                    _ if queue >= 100 => now * 0.5,
                    _ if queue >= 40 => now * 0.8,
                    Some(band) if band < now * 0.8 => band * 0.8,
                    _ if link.bandwidth_bps.is_none() || queue > 15 => now,
                    limit => (now * grow).min(limit.unwrap_or(f64::INFINITY) * 1.1),
                }
                .clamp(150_000.0, TOP as f64) as u64;
            }
        })
    };
    let screen = {
        let (ana, rate) = (ana.clone(), rate.clone());
        tokio::spawn(async move {
            let need = MediaEvent::NeedKeyframe {
                track: VideoTrack::Screen,
                layer: Layer::Good,
            };
            let mut seen = 0;
            loop {
                let moving = clock.elapsed() >= Duration::from_secs(still);
                let fps = if moving { 30 } else { 5 };
                tokio::time::sleep(Duration::from_millis(1_000 / fps)).await;
                let asks = ana.count(|e| *e == need);
                let key = asks > seen;
                seen = asks;
                // Um quadro-chave leva uns 0,2 s da taxa, também com a tela parada.
                let size = match (key, moving) {
                    (true, _) => *rate.lock().unwrap() / 8 / 5,
                    (_, true) => *rate.lock().unwrap() / 8 / fps,
                    _ => 800,
                };
                let frame = OutFrame {
                    time_us: since(),
                    key,
                    data: vec![7; size as usize].into(),
                };
                let _ = ana.media.send_video(VideoTrack::Screen, Layer::Good, frame);
            }
        })
    };
    let mut woke = Woke {
        video: vec![0.0; secs as usize],
        ..Woke::default()
    };
    let (mut late, mut last) = (Vec::new(), None);
    let sound = beto.media.sound();
    while clock.elapsed() < Duration::from_secs(still + secs) {
        tokio::time::sleep(Duration::from_millis(2)).await;
        let now = since();
        let mut frames = Vec::new();
        drain_video(&beto, &mut frames);
        let packets = std::iter::from_fn(|| sound.try_next().ok().flatten());
        let packets = packets.map(|p| (now.saturating_sub(p.time_us)) as f64 / 1e3);
        if now < still * 1_000_000 {
            packets.for_each(drop);
            woke.rate = *rate.lock().unwrap();
            continue;
        }
        late.extend(packets);
        let bytes: usize = frames.iter().map(|f| f.data.len()).sum();
        let at = (now / 1_000_000 - still) as usize;
        if let Some(video) = woke.video.get_mut(at) {
            *video += bytes as f64 * 8.0 / 1e6;
        }
        let gap = (now - *last.get_or_insert(now)) as f64 / 1e6;
        woke.freeze = woke.freeze.max(gap);
        if !frames.is_empty() {
            last = Some(now);
        }
    }
    for task in [speak, app, screen] {
        task.abort();
    }
    woke.slow_ms = late.iter().filter(|ms| **ms > 100.0).count() * 20;
    late.sort_by(f64::total_cmp);
    woke.p95 = late[(late.len() - 1) * 95 / 100];
    woke.worst = late[late.len() - 1];
    for video in &mut woke.video {
        *video = (*video * 10.0).round() / 10.0;
    }
    woke
}

/// `cargo test -p jambo-core -- --ignored bancada_da_tela_que_acorda --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "demora minutos e mostra números"]
async fn bancada_da_tela_que_acorda() {
    for mbps in [1, 2, 5, 100] {
        let woke = wake_the_screen(home(mbps, 0.0), 20).await;
        println!("| {mbps} Mbps | {woke:?} |");
    }
}

/// Abrir a tela sobe rápido até achar o limite. Quem segura a voz nessa hora é o ritmo do vídeo.
/// `cargo test -p jambo-core -- --ignored bancada_da_tela_que_comeca --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "demora minutos e mostra números"]
async fn bancada_da_tela_que_comeca() {
    for mbps in [1, 2, 3, 5, 100] {
        for grow in [GROW, FAST] {
            let woke = show_the_screen(home(mbps, 0.0), 0, 150_000, grow, 12).await;
            println!("| {mbps} Mbps | {grow} | {woke:?} |");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tela_que_comeca_subindo_rapido_nao_atrasa_a_voz() {
    for mbps in [1, 3] {
        let woke = show_the_screen(home(mbps, 0.0), 0, 150_000, FAST, 12).await;
        println!("| {mbps} Mbps | {woke:?} |");
        assert!(woke.p95 < 100.0 && woke.slow_ms <= 400, "{mbps}: {woke:?}");
    }
}

/// O iroh procura caminhos de minuto em minuto, e troca entre os endereços diretos da mesma pessoa.
/// A internet dos dois é a mesma: o que se mediu continua valendo.
#[tokio::test(flavor = "multi_thread")]
async fn trocar_de_endereco_direto_nao_zera_a_banda() {
    let (ana, beto, net, _relay) = two_ways(true).await;
    net.both(|road| road.delay = Duration::from_millis(20));
    let (ana, beto) = (Arc::new(ana), Arc::new(beto));
    ana.media.start(Track::Video(VideoTrack::Screen));
    beto.media
        .watch(&ana.id(), VideoTrack::Screen, true)
        .unwrap();
    let screen = Fake {
        fps: 30,
        bps: 3_000_000,
        key_times: 4,
        layer: Layer::Good,
    };
    let screen = tokio::spawn(screen.run(ana.clone(), Instant::now()));
    let band = || ana.link(&beto).and_then(|link| link.bandwidth_bps);
    wait("medir a banda", PATIENCE, || {
        band().is_some_and(|bps| bps > 4_000_000)
    })
    .await;
    let conn = ana.link_now(&beto).conn.clone();
    let path = || {
        conn.paths()
            .iter()
            .find(|p| p.is_selected())
            .map(|p| p.id())
    };
    let first = path();
    // Outro endereço dos dois, mais perto.
    let near = Net::open(ana.addr(), beto.addr(), Road::GOOD, Road::GOOD);
    ana.endpoint.add_external_addr(near.for_v6).await;
    beto.endpoint.add_external_addr(near.for_v4).await;
    let start = Instant::now();
    let mut least = u64::MAX;
    let mut changed = None;
    while start.elapsed() < Duration::from_secs(8) {
        tokio::time::sleep(Duration::from_millis(20)).await;
        least = least.min(band().unwrap_or(0));
        if path().is_some() && path() != first {
            changed.get_or_insert(start.elapsed());
        }
    }
    screen.abort();
    println!("outro caminho em {changed:?}; a menor banda foi {least}");
    assert!(changed.is_some(), "o caminho não mudou");
    assert!(least > 3_000_000, "caiu pra {least}");
}
