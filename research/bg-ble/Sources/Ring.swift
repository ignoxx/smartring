import BackgroundTasks
import CoreBluetooth

/// Background-BLE probe. Keeps a pending or open connection to the ring; state restoration relaunches
/// the app if iOS kills it. Whenever anything wakes the app and a sync is due, it sets the ring clock and
/// reads every history type (read-only: block acks only, never Health_Delete*).
/// The question it answers: what keeps waking the app while the phone is locked, and how often?
final class RingLink: NSObject, ObservableObject {
    static let shared = RingLink()
    static let ringName = "Smart Ring XXXX"
    static let syncEvery: TimeInterval = 15 * 60
    static let refreshTask = "dev.ignoxx.ringprobe.refresh"

    @Published private(set) var status = "starting"
    private var central: CBCentralManager!
    private var ring: CBPeripheral?
    private var writeChar: CBCharacteristic?
    private var notifying: Set<CBUUID> = []
    private var pending: [(type: UInt16, name: String)] = []  // history types left in the current sync
    private var block: [Data] = []                            // data payloads of the current history block
    private var timeout: DispatchWorkItem?
    private var lastWakeLog = Date.distantPast
    private let defaults = UserDefaults.standard

    private var ringID: UUID? {
        get { defaults.string(forKey: "ringID").flatMap(UUID.init) }
        set { defaults.set(newValue?.uuidString, forKey: "ringID") }
    }
    private var lastSync: Date {
        get { defaults.object(forKey: "lastSync") as? Date ?? .distantPast }
        set { defaults.set(newValue, forKey: "lastSync") }
    }

    private override init() {
        super.init()
        central = CBCentralManager(delegate: self, queue: nil, options: [CBCentralManagerOptionRestoreIdentifierKey: "ring-relay"])
    }

    private func log(_ msg: String) { Log.shared.event(msg) }

    // MARK: Connection

    /// Connects to the remembered ring (a pending connect never times out, so iOS completes it
    /// in the background whenever the ring is in range). The first run scans by name in the foreground.
    func connect() {
        guard central.state == .poweredOn else { return }
        if ring == nil, let id = ringID {
            ring = central.retrievePeripherals(withIdentifiers: [id]).first
            ring?.delegate = self
        }
        guard let ring else {
            status = "scanning for ring"
            central.scanForPeripherals(withServices: nil)
            return
        }
        if ring.state == .connected {
            ring.discoverServices(nil)
        } else {
            status = "waiting for ring"
            central.connect(ring)
        }
    }

    func forget() {
        if let ring { central.cancelPeripheralConnection(ring) }
        ring = nil; ringID = nil; writeChar = nil
        connect()
    }

    // MARK: Sync

    func syncIfDue(_ reason: String) {
        if Date.now.timeIntervalSince(lastSync) >= Self.syncEvery { sync(reason) }
    }

    func sync(_ reason: String) {
        guard let ring, let writeChar, pending.isEmpty else { return }
        log("sync (\(reason))")
        status = "syncing"
        ring.writeValue(YC.frame(YC.setTime, YC.bleTime(.now)), for: writeChar, type: .withResponse)
        pending = YC.history
        nextHistory()
    }

    private func nextHistory() {
        timeout?.cancel()
        guard let (type, name) = pending.first else {
            lastSync = .now
            status = "connected, synced \(Date.now.formatted(date: .omitted, time: .shortened))"
            log("sync done")
            return
        }
        block = []
        send(type)
        let item = DispatchWorkItem { [weak self] in
            self?.log("\(name): no reply")
            self?.finishHistory()
        }
        timeout = item
        DispatchQueue.main.asyncAfter(deadline: .now() + 8, execute: item)
    }

    private func finishHistory() {
        if !pending.isEmpty { pending.removeFirst() }
        nextHistory()
    }

    private func send(_ type: UInt16, _ payload: Data = Data()) {
        guard let ring, let writeChar else { return }
        ring.writeValue(YC.frame(type, payload), for: writeChar, type: .withResponse)
    }

    /// Header (record count) on 01 → data frames on 03 → trailer 0x0580 [packets, bytes, crc16] on 01.
    private func handle(_ data: Data, channel: String) {
        Log.shared.frame(channel, data)
        guard let (type, payload, _) = YC.parse(data), let current = pending.first else { return }
        if channel == "03" {
            block.append(payload)
        } else if type == current.type {
            if payload.count < 2 || payload.prefix(2) == Data([0, 0]) {
                log("\(current.name): empty")
                finishHistory()
            }
            // otherwise the header carries the record count; wait for the trailer
        } else if type == YC.block, payload.count >= 6 {
            let packets = Int(YC.u16(payload, 0)), size = Int(YC.u16(payload, 2)), crc = YC.u16(payload, 4)
            let all = block.reduce(Data(), +)
            let ok = block.count == packets && all.count == size && YC.crc16(all) == crc
            log("\(current.name): \(size) bytes\(ok ? "" : " CRC MISMATCH")")
            send(YC.block, Data([ok ? 0 : 4]))
            finishHistory()
        }
    }

    // MARK: Background refresh (secondary wake source, opportunistic)

    func scheduleRefresh() {
        let req = BGAppRefreshTaskRequest(identifier: Self.refreshTask)
        req.earliestBeginDate = .now + Self.syncEvery
        try? BGTaskScheduler.shared.submit(req)
    }

    func handleRefresh(_ task: BGAppRefreshTask) {
        log("woken by background refresh")
        scheduleRefresh()
        if ring?.state == .connected { syncIfDue("refresh") } else { connect() }
        DispatchQueue.main.asyncAfter(deadline: .now() + 25) { task.setTaskCompleted(success: true) }
    }
}

extension RingLink: CBCentralManagerDelegate {
    func centralManager(_ central: CBCentralManager, willRestoreState dict: [String: Any]) {
        let restored = dict[CBCentralManagerRestoredStatePeripheralsKey] as? [CBPeripheral] ?? []
        log("relaunched by iOS (state restoration, \(restored.count) peripheral)")
        if let p = restored.first { ring = p; p.delegate = self }
    }

    func centralManagerDidUpdateState(_ central: CBCentralManager) {
        guard central.state == .poweredOn else { status = "bluetooth unavailable (\(central.state.rawValue))"; return }
        connect()
    }

    func centralManager(_ central: CBCentralManager, didDiscover p: CBPeripheral, advertisementData: [String: Any], rssi: NSNumber) {
        let name = advertisementData[CBAdvertisementDataLocalNameKey] as? String ?? p.name
        guard name == Self.ringName else { return }
        central.stopScan()
        log("found ring \(p.identifier.uuidString.prefix(8))")
        ringID = p.identifier; ring = p; p.delegate = self
        connect()
    }

    func centralManager(_ central: CBCentralManager, didConnect p: CBPeripheral) {
        log("connected")
        status = "connected"
        notifying = []
        p.discoverServices(nil)
    }

    func centralManager(_ central: CBCentralManager, didDisconnectPeripheral p: CBPeripheral, error: Error?) {
        log("disconnected \(error?.localizedDescription ?? "")")
        writeChar = nil; pending = []; timeout?.cancel()
        status = "waiting for ring"
        central.connect(p)
    }

    func centralManager(_ central: CBCentralManager, didFailToConnect p: CBPeripheral, error: Error?) {
        log("connect failed \(error?.localizedDescription ?? "")")
        central.connect(p)
    }
}

extension RingLink: CBPeripheralDelegate {
    func peripheral(_ p: CBPeripheral, didDiscoverServices error: Error?) {
        for s in p.services ?? [] { p.discoverCharacteristics(nil, for: s) }
    }

    /// Subscribes to every notifying characteristic: besides the YC channels, any of them
    /// (HR 2a37, WeChat steps fea1, …) may be what keeps the app awake in the background.
    func peripheral(_ p: CBPeripheral, didDiscoverCharacteristicsFor s: CBService, error: Error?) {
        for ch in s.characteristics ?? [] {
            if ch.uuid == YC.write { writeChar = ch }
            if !ch.properties.isDisjoint(with: [.notify, .indicate]) { p.setNotifyValue(true, for: ch) }
        }
    }

    func peripheral(_ p: CBPeripheral, didUpdateNotificationStateFor ch: CBCharacteristic, error: Error?) {
        guard ch.isNotifying else { return }
        notifying.insert(ch.uuid)
        if notifying.isSuperset(of: [YC.write, YC.extra]) && [YC.write, YC.extra].contains(ch.uuid) { syncIfDue("connect") }
    }

    func peripheral(_ p: CBPeripheral, didUpdateValueFor ch: CBCharacteristic, error: Error?) {
        guard let data = ch.value else { return }
        switch ch.uuid {
        case YC.write: handle(data, channel: "01")
        case YC.extra: handle(data, channel: "03")
        default:
            // Unsolicited notification: log at most once a minute, then sync if due.
            if Date.now.timeIntervalSince(lastWakeLog) > 60 {
                lastWakeLog = .now
                log("notify \(ch.uuid.uuidString) \(data.hex)")
            }
            syncIfDue("notify \(ch.uuid.uuidString)")
        }
    }
}
