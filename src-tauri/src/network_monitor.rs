use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr, TcpStream, UdpSocket};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;

const IF_TYPE_ETHERNET: u32 = 6;
const IF_TYPE_PPP: u32 = 23;
const IF_TYPE_LOOPBACK: u32 = 24;
const IF_TYPE_PROP_VIRTUAL: u32 = 53;
const IF_TYPE_WIFI: u32 = 71;
const IF_TYPE_TUNNEL: u32 = 131;
const IF_TYPE_WWANPP: u32 = 243;
const IF_TYPE_WWANPP2: u32 = 244;

const PING_COOLDOWN: Duration = Duration::from_secs(3);
const PING_TIMEOUT: Duration = Duration::from_millis(1000);
const NETWORK_CACHE_DEFAULT_TTL: Duration = Duration::from_millis(450);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NetworkSnapshot {
    pub online: bool,
    pub kind: String,
    pub adapter_name: String,
    pub local_ip: String,
    pub rx_bytes_per_sec: u64,
    pub tx_bytes_per_sec: u64,
    pub ping_ms: Option<u32>,
    pub ping_host: String,
    #[serde(default)]
    pub link_speed_bps: Option<u64>,
    #[serde(default)]
    pub session_rx_bytes: u64,
    #[serde(default)]
    pub session_tx_bytes: u64,
    #[serde(default)]
    pub session_started_at_ms: u64,
}

#[derive(Debug, Clone)]
pub struct AdapterSample {
    pub is_up: bool,
    pub is_hardware: bool,
    pub is_filter: bool,
    pub if_type: u32,
    pub link_speed: u64,
    pub in_octets: u64,
    pub out_octets: u64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterSummary {
    pub online: bool,
    pub kind: &'static str,
    pub adapter_name: String,
    pub total_in: u64,
    pub total_out: u64,
    pub link_speed_bps: Option<u64>,
}

#[derive(Debug, Default)]
struct MonitorState {
    last_counters: Option<(Instant, u64, u64)>,
    last_adapter_name: String,
    session_rx_bytes: u64,
    session_tx_bytes: u64,
    session_started_at_ms: u64,
    last_ping_at: Option<Instant>,
    cached_ping_ms: Option<u32>,
    cached_ping_host: String,
    cached_snapshot: Option<(Instant, NetworkSnapshot)>,
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

static MONITOR_STATE: OnceLock<Mutex<MonitorState>> = OnceLock::new();

fn state_lock() -> &'static Mutex<MonitorState> {
    MONITOR_STATE.get_or_init(|| Mutex::new(MonitorState::default()))
}

pub fn invalidate_network_cache() {
    let mut st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
    st.cached_snapshot = None;
}

struct MibTableGuard(*mut MIB_IF_TABLE2);

impl Drop for MibTableGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                FreeMibTable(self.0 as *const _);
            }
        }
    }
}

fn utf16_array_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

fn known_finite_speed(speed: u64) -> u64 {
    if speed == u64::MAX || speed > 1_000_000_000_000 {
        0
    } else {
        speed
    }
}

/// Computes `(rx_bytes_per_sec, tx_bytes_per_sec)` safely across counter resets or ultra-short ticks.
pub fn compute_throughput_rates(
    prev: Option<(Instant, u64, u64)>,
    now: Instant,
    cur_in: u64,
    cur_out: u64,
) -> (u64, u64) {
    let Some((prev_at, prev_in, prev_out)) = prev else {
        return (0, 0);
    };
    let Some(elapsed) = now.checked_duration_since(prev_at) else {
        return (0, 0);
    };
    let secs = elapsed.as_secs_f64();
    if secs < 0.05 || cur_in < prev_in || cur_out < prev_out {
        return (0, 0);
    }
    let rx = ((cur_in - prev_in) as f64 / secs).round().max(0.0) as u64;
    let tx = ((cur_out - prev_out) as f64 / secs).round().max(0.0) as u64;
    (rx, tx)
}

/// Computes safe cumulative session byte deltas across adapter switches or counter resets.
pub fn compute_session_byte_delta(
    prev_adapter: &str,
    cur_adapter: &str,
    prev: Option<(Instant, u64, u64)>,
    cur_in: u64,
    cur_out: u64,
) -> (u64, u64) {
    let Some((_, prev_in, prev_out)) = prev else {
        return (0, 0);
    };
    if prev_adapter.is_empty()
        || !prev_adapter.eq_ignore_ascii_case(cur_adapter)
        || cur_in < prev_in
        || cur_out < prev_out
    {
        return (0, 0);
    }
    const MAX_SANE_TICK_DELTA: u64 = 100 * 1024 * 1024 * 1024;
    let dx = cur_in.saturating_sub(prev_in);
    let dy = cur_out.saturating_sub(prev_out);
    if dx > MAX_SANE_TICK_DELTA || dy > MAX_SANE_TICK_DELTA {
        return (0, 0);
    }
    (dx, dy)
}

/// Aggregates active non-loopback network adapters with primary link speed (`bps`).
pub fn summarize_adapter_samples_detailed(samples: &[AdapterSample]) -> AdapterSummary {
    let mut best_hw: Option<&AdapterSample> = None;
    let mut hw_in = 0u64;
    let mut hw_out = 0u64;

    for s in samples {
        if !s.is_up || !s.is_hardware || s.is_filter {
            continue;
        }
        if s.if_type != IF_TYPE_ETHERNET && s.if_type != IF_TYPE_WIFI {
            continue;
        }
        hw_in = hw_in.saturating_add(s.in_octets);
        hw_out = hw_out.saturating_add(s.out_octets);
        let take = match best_hw {
            None => true,
            Some(prev) => {
                (s.in_octets + s.out_octets > prev.in_octets + prev.out_octets
                    && known_finite_speed(s.link_speed) >= known_finite_speed(prev.link_speed))
                    || known_finite_speed(s.link_speed) > known_finite_speed(prev.link_speed)
            }
        };
        if take {
            best_hw = Some(s);
        }
    }

    if let Some(primary) = best_hw {
        let kind = if primary.if_type == IF_TYPE_WIFI {
            "wifi"
        } else {
            "ethernet"
        };
        let speed = known_finite_speed(primary.link_speed);
        return AdapterSummary {
            online: true,
            kind,
            adapter_name: primary.name.clone(),
            total_in: hw_in,
            total_out: hw_out,
            link_speed_bps: (speed > 0).then_some(speed),
        };
    }

    let mut best_fb: Option<&AdapterSample> = None;
    let mut fb_in = 0u64;
    let mut fb_out = 0u64;
    for s in samples {
        if !s.is_up || s.is_filter || s.if_type == IF_TYPE_LOOPBACK {
            continue;
        }
        let supported = matches!(
            s.if_type,
            IF_TYPE_ETHERNET
                | IF_TYPE_WIFI
                | IF_TYPE_PPP
                | IF_TYPE_PROP_VIRTUAL
                | IF_TYPE_TUNNEL
                | IF_TYPE_WWANPP
                | IF_TYPE_WWANPP2
        );
        if !supported {
            continue;
        }
        if !s.is_hardware && s.in_octets == 0 && s.out_octets == 0 {
            continue;
        }
        fb_in = fb_in.saturating_add(s.in_octets);
        fb_out = fb_out.saturating_add(s.out_octets);
        let take = match best_fb {
            None => true,
            Some(prev) => {
                let s_nic = s.if_type == IF_TYPE_ETHERNET || s.if_type == IF_TYPE_WIFI;
                let p_nic = prev.if_type == IF_TYPE_ETHERNET || prev.if_type == IF_TYPE_WIFI;
                (s_nic && !p_nic)
                    || (s_nic == p_nic
                        && (s.in_octets + s.out_octets) > (prev.in_octets + prev.out_octets))
            }
        };
        if take {
            best_fb = Some(s);
        }
    }

    if let Some(fb) = best_fb {
        let kind = if fb.if_type == IF_TYPE_WIFI {
            "wifi"
        } else {
            "ethernet"
        };
        let speed = known_finite_speed(fb.link_speed);
        return AdapterSummary {
            online: true,
            kind,
            adapter_name: fb.name.clone(),
            total_in: fb_in,
            total_out: fb_out,
            link_speed_bps: (speed > 0).then_some(speed),
        };
    }

    AdapterSummary {
        online: false,
        kind: "offline",
        adapter_name: "Нет подключения".to_string(),
        total_in: 0,
        total_out: 0,
        link_speed_bps: None,
    }
}

/// Aggregates active non-loopback network adapters into `(online, kind, adapter_name, total_in, total_out)`.
pub fn summarize_adapter_samples(samples: &[AdapterSample]) -> (bool, &'static str, String, u64, u64) {
    let s = summarize_adapter_samples_detailed(samples);
    (s.online, s.kind, s.adapter_name, s.total_in, s.total_out)
}

fn collect_adapter_samples() -> Vec<AdapterSample> {
    unsafe {
        let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table_ptr).is_err() || table_ptr.is_null() {
            return Vec::new();
        }
        let _guard = MibTableGuard(table_ptr);
        let table = &*table_ptr;
        let rows: &[MIB_IF_ROW2] =
            std::slice::from_raw_parts(table.Table.as_ptr(), table.NumEntries as usize);

        rows.iter()
            .map(|row| {
                let bits = row.InterfaceAndOperStatusFlags._bitfield;
                let alias = utf16_array_to_string(&row.Alias);
                let desc = utf16_array_to_string(&row.Description);
                let name = if !alias.is_empty() { alias } else { desc };
                AdapterSample {
                    is_up: row.OperStatus == IfOperStatusUp,
                    is_hardware: (bits & 0x01) != 0,
                    is_filter: (bits & 0x02) != 0,
                    if_type: row.Type,
                    link_speed: row.TransmitLinkSpeed,
                    in_octets: row.InOctets,
                    out_octets: row.OutOctets,
                    name,
                }
            })
            .collect()
    }
}

fn detect_local_ipv4() -> String {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        return String::new();
    };
    if sock.connect("1.1.1.1:80").is_err() {
        return String::new();
    }
    match sock.local_addr() {
        Ok(SocketAddr::V4(addr)) if !addr.ip().is_loopback() => addr.ip().to_string(),
        Ok(SocketAddr::V6(addr)) => match IpAddr::V6(*addr.ip()) {
            IpAddr::V6(v6) => v6.to_string(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

fn measure_tcp_ping() -> Option<(u32, &'static str)> {
    let targets: [(&str, SocketAddr); 2] = [
        ("1.1.1.1", SocketAddr::from(([1, 1, 1, 1], 443))),
        ("8.8.8.8", SocketAddr::from(([8, 8, 8, 8], 53))),
    ];
    for (host, addr) in targets {
        let start = Instant::now();
        if TcpStream::connect_timeout(&addr, PING_TIMEOUT).is_ok() {
            let ms = (start.elapsed().as_secs_f64() * 1000.0).round().max(1.0) as u32;
            return Some((ms, host));
        }
    }
    None
}

pub fn get_network_snapshot(probe_ping: bool) -> NetworkSnapshot {
    get_network_snapshot_cached(probe_ping, NETWORK_CACHE_DEFAULT_TTL)
}

/// Shared single-source network sampler (`FR-25`, `AD-14`): serves cached `GetIfTable2` snapshot
/// when another consumer (Task Manager, PrismBar taskbar, or Network flyout) already sampled
/// within `max_age` and no fresh TCP ping probe is due.
pub fn get_network_snapshot_cached(probe_ping: bool, max_age: Duration) -> NetworkSnapshot {
    let now = Instant::now();
    {
        let st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
        let ping_due = probe_ping
            && st
                .last_ping_at
                .is_none_or(|t| now.saturating_duration_since(t) >= PING_COOLDOWN);
        if !ping_due {
            if let Some((captured_at, ref snap)) = st.cached_snapshot {
                if now.saturating_duration_since(captured_at) < max_age {
                    return snap.clone();
                }
            }
        }
    }

    let samples = collect_adapter_samples();
    let summary = summarize_adapter_samples_detailed(&samples);
    let online = summary.online;
    let kind = summary.kind;
    let adapter_name = summary.adapter_name;
    let total_in = summary.total_in;
    let total_out = summary.total_out;
    let link_speed_bps = summary.link_speed_bps;
    let now = Instant::now();
    let now_ms = now_unix_ms();

    let (
        rx_bytes_per_sec,
        tx_bytes_per_sec,
        session_rx_bytes,
        session_tx_bytes,
        session_started_at_ms,
        should_probe_ping,
        cached_ping_ms,
        cached_ping_host,
    ) = {
        let mut st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
        if st.session_started_at_ms == 0 {
            st.session_started_at_ms = now_ms;
        }
        let (rx, tx) = if online {
            let rates = compute_throughput_rates(st.last_counters, now, total_in, total_out);
            let (drx, dtx) = compute_session_byte_delta(
                &st.last_adapter_name,
                &adapter_name,
                st.last_counters,
                total_in,
                total_out,
            );
            st.session_rx_bytes = st.session_rx_bytes.saturating_add(drx);
            st.session_tx_bytes = st.session_tx_bytes.saturating_add(dtx);
            rates
        } else {
            (0, 0)
        };
        st.last_counters = if online {
            Some((now, total_in, total_out))
        } else {
            None
        };
        st.last_adapter_name = if online {
            adapter_name.clone()
        } else {
            String::new()
        };
        let cooldown_ok = st
            .last_ping_at
            .is_none_or(|t| now.saturating_duration_since(t) >= PING_COOLDOWN);
        (
            rx,
            tx,
            st.session_rx_bytes,
            st.session_tx_bytes,
            st.session_started_at_ms,
            online && probe_ping && cooldown_ok,
            if online { st.cached_ping_ms } else { None },
            if online && !st.cached_ping_host.is_empty() {
                st.cached_ping_host.clone()
            } else {
                "1.1.1.1".to_string()
            },
        )
    };

    let (ping_ms, ping_host) = if should_probe_ping {
        let probed = measure_tcp_ping();
        let mut st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
        st.last_ping_at = Some(Instant::now());
        if let Some((ms, host)) = probed {
            st.cached_ping_ms = Some(ms);
            st.cached_ping_host = host.to_string();
            (Some(ms), host.to_string())
        } else {
            (st.cached_ping_ms, cached_ping_host)
        }
    } else {
        (cached_ping_ms, cached_ping_host)
    };

    let local_ip = if online {
        detect_local_ipv4()
    } else {
        String::new()
    };

    let snapshot = NetworkSnapshot {
        online,
        kind: kind.to_string(),
        adapter_name: if adapter_name.is_empty() {
            if online {
                "Сетевой адаптер".to_string()
            } else {
                "Нет подключения".to_string()
            }
        } else {
            adapter_name
        },
        local_ip,
        rx_bytes_per_sec,
        tx_bytes_per_sec,
        ping_ms,
        ping_host,
        link_speed_bps,
        session_rx_bytes,
        session_tx_bytes,
        session_started_at_ms,
    };

    {
        let mut st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
        st.cached_snapshot = Some((Instant::now(), snapshot.clone()));
    }
    snapshot
}

fn apply_session_reset_state(
    st: &mut MonitorState,
    summary: &AdapterSummary,
    now: Instant,
    now_ms: u64,
) -> Option<NetworkSnapshot> {
    st.session_rx_bytes = 0;
    st.session_tx_bytes = 0;
    st.session_started_at_ms = now_ms;
    st.last_counters = if summary.online {
        Some((now, summary.total_in, summary.total_out))
    } else {
        None
    };
    st.last_adapter_name = if summary.online {
        summary.adapter_name.clone()
    } else {
        String::new()
    };
    if let Some((_, ref mut snap)) = st.cached_snapshot {
        snap.session_rx_bytes = 0;
        snap.session_tx_bytes = 0;
        snap.session_started_at_ms = now_ms;
        Some(snap.clone())
    } else {
        None
    }
}

/// Zeroes cumulative PrismBar session RX/TX counters, advances the counter baseline to current
/// adapter octets so pre-reset bytes are never re-accumulated, and updates `session_started_at_ms`
/// without resetting live adapter throughput (`FR-19`).
pub fn reset_network_session() -> NetworkSnapshot {
    let samples = collect_adapter_samples();
    let summary = summarize_adapter_samples_detailed(&samples);
    let now = Instant::now();
    let now_ms = now_unix_ms();
    let updated_cached = {
        let mut st = state_lock().lock().unwrap_or_else(|e| e.into_inner());
        apply_session_reset_state(&mut st, &summary, now, now_ms)
    };
    updated_cached.unwrap_or_else(|| get_network_snapshot(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_throughput_handles_first_sample_short_tick_and_counter_reset() {
        let t0 = Instant::now();
        assert_eq!(compute_throughput_rates(None, t0, 1000, 500), (0, 0));

        // Too-short elapsed window (< 50ms) yields zero instead of noisy spike
        let t_short = t0 + Duration::from_millis(20);
        assert_eq!(
            compute_throughput_rates(Some((t0, 1000, 500)), t_short, 2000, 1000),
            (0, 0)
        );

        // Counter reset / rollback yields zero without underflow
        let t2 = t0 + Duration::from_secs(2);
        assert_eq!(
            compute_throughput_rates(Some((t0, 5000, 5000)), t2, 1000, 6000),
            (0, 0)
        );

        // Exact 2s delta -> 2048 B / 2s = 1024 B/s, 1024 B / 2s = 512 B/s
        assert_eq!(
            compute_throughput_rates(Some((t0, 1000, 500)), t2, 3048, 1524),
            (1024, 512)
        );
    }

    #[test]
    fn summarize_adapter_samples_prefers_hardware_nic_then_fallback() {
        let offline = summarize_adapter_samples(&[AdapterSample {
            is_up: true,
            is_hardware: false,
            is_filter: false,
            if_type: IF_TYPE_LOOPBACK,
            link_speed: 10_000_000_000,
            in_octets: 100,
            out_octets: 100,
            name: "Loopback".into(),
        }]);
        assert!(!offline.0);
        assert_eq!(offline.1, "offline");

        let wifi_and_eth = summarize_adapter_samples(&[
            AdapterSample {
                is_up: true,
                is_hardware: true,
                is_filter: false,
                if_type: IF_TYPE_WIFI,
                link_speed: 600_000_000,
                in_octets: 400,
                out_octets: 200,
                name: "Wi-Fi".into(),
            },
            AdapterSample {
                is_up: true,
                is_hardware: true,
                is_filter: false,
                if_type: IF_TYPE_ETHERNET,
                link_speed: 1_000_000_000,
                in_octets: 1000,
                out_octets: 500,
                name: "Ethernet".into(),
            },
        ]);
        assert_eq!(
            wifi_and_eth,
            (true, "ethernet", "Ethernet".into(), 1400, 700)
        );
    }

    #[test]
    fn live_network_snapshot_non_probe_does_not_panic() {
        invalidate_network_cache();
        let snap = get_network_snapshot(false);
        assert!(matches!(snap.kind.as_str(), "ethernet" | "wifi" | "offline"));
        assert!(!snap.ping_host.is_empty());

        // Second call within TTL hits shared cache without re-querying GetIfTable2
        let cached = get_network_snapshot_cached(false, Duration::from_secs(5));
        assert_eq!(snap, cached);
    }

    #[test]
    fn link_speed_session_traffic_accumulation_and_reset_work_safely() {
        let summary = summarize_adapter_samples_detailed(&[AdapterSample {
            is_up: true,
            is_hardware: true,
            is_filter: false,
            if_type: IF_TYPE_ETHERNET,
            link_speed: 2_500_000_000,
            in_octets: 10_000,
            out_octets: 5_000,
            name: "Ethernet 2.5G".into(),
        }]);
        assert!(summary.online);
        assert_eq!(summary.link_speed_bps, Some(2_500_000_000));

        let t0 = Instant::now();
        // Same adapter normal counter advance -> exact delta
        assert_eq!(
            compute_session_byte_delta("Ethernet", "Ethernet", Some((t0, 1000, 500)), 3500, 1500),
            (2500, 1000)
        );
        // Adapter switch -> 0 delta (prevents bogus jump across adapters)
        assert_eq!(
            compute_session_byte_delta("Ethernet", "Wi-Fi", Some((t0, 1000, 500)), 99999, 88888),
            (0, 0)
        );
        // Counter wrap / rollback -> 0 delta
        assert_eq!(
            compute_session_byte_delta("Ethernet", "Ethernet", Some((t0, 5000, 5000)), 100, 6000),
            (0, 0)
        );

        // Reset zeroes session RX/TX and advances baseline so pre-reset octets are never added back
        let mut st = MonitorState {
            last_counters: Some((t0, 100_000, 50_000)),
            last_adapter_name: "Ethernet 2.5G".into(),
            session_rx_bytes: 25_000,
            session_tx_bytes: 12_000,
            session_started_at_ms: 1_000,
            ..Default::default()
        };
        let reset_at = t0 + Duration::from_secs(5);
        // Adapter accumulated 50_000 RX / 20_000 TX between last poll and reset
        let reset_summary = AdapterSummary {
            online: true,
            kind: "ethernet",
            adapter_name: "Ethernet 2.5G".into(),
            total_in: 150_000,
            total_out: 70_000,
            link_speed_bps: Some(2_500_000_000),
        };
        apply_session_reset_state(&mut st, &reset_summary, reset_at, 6_000);
        assert_eq!(st.session_rx_bytes, 0);
        assert_eq!(st.session_tx_bytes, 0);
        assert_eq!(st.session_started_at_ms, 6_000);
        assert_eq!(st.last_counters, Some((reset_at, 150_000, 70_000)));
        // Next poll after reset at 152_000 / 71_500 must ONLY accumulate post-reset delta (2_000 / 1_500)
        let (post_rx, post_tx) = compute_session_byte_delta(
            &st.last_adapter_name,
            "Ethernet 2.5G",
            st.last_counters,
            152_000,
            71_500,
        );
        assert_eq!((post_rx, post_tx), (2_000, 1_500));

        let _ = get_network_snapshot(false);
        let reset = reset_network_session();
        assert_eq!(reset.session_rx_bytes, 0);
        assert_eq!(reset.session_tx_bytes, 0);
        assert!(reset.session_started_at_ms > 0);
    }
}
