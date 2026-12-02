import CoreBluetooth

/// Yucheng frame helpers, a port of research/ble-probe/yc.py.
/// Frame: [group, key, len_lo, len_hi, payload..., crc_lo, crc_hi], len = payload + 6.
enum YC {
    static let service = CBUUID(string: "BE940000-7333-BE46-B7AE-689E71722BD5")
    static let write = CBUUID(string: "BE940001-7333-BE46-B7AE-689E71722BD5")
    static let extra = CBUUID(string: "BE940003-7333-BE46-B7AE-689E71722BD5")

    static let setTime: UInt16 = 0x0100
    static let block: UInt16 = 0x0580
    /// Read-only history queries (Health_History* in the SDK) that this ring answers.
    static let history: [(type: UInt16, name: String)] = [
        (0x0502, "sport"), (0x0504, "sleep"), (0x0506, "heart"), (0x0508, "blood"),
        (0x0509, "all"), (0x051A, "spo2"), (0x052D, "sport-mode"),
    ]

    static func crc16(_ data: Data) -> UInt16 {
        var s: UInt16 = 0xFFFF
        for b in data {
            s = (s << 8 | s >> 8) ^ UInt16(b)
            s ^= (s & 0xFF) >> 4
            s ^= s << 12
            s ^= (s & 0xFF) << 5
        }
        return s
    }

    static func frame(_ type: UInt16, _ payload: Data = Data()) -> Data {
        let len = UInt16(payload.count + 6)
        var d = Data([UInt8(type >> 8), UInt8(type & 0xFF), UInt8(len & 0xFF), UInt8(len >> 8)]) + payload
        let crc = crc16(d)
        d += [UInt8(crc & 0xFF), UInt8(crc >> 8)]
        return d
    }

    /// Returns (dataType, payload, crcOk), or nil for frames too short to parse.
    static func parse(_ raw: Data) -> (type: UInt16, payload: Data, ok: Bool)? {
        let d = Data(raw)  // rebase indices to 0
        guard d.count >= 6 else { return nil }
        let n = Int(u16(d, 2))
        guard n >= 6, d.count >= n else { return nil }
        return (UInt16(d[0]) << 8 | UInt16(d[1]), d.subdata(in: 4..<n - 2), crc16(d.prefix(n - 2)) == u16(d, n - 2))
    }

    static func u16(_ d: Data, _ i: Int) -> UInt16 { UInt16(d[i]) | UInt16(d[i + 1]) << 8 }

    /// TimeUtil.makeBleTime: year u16 LE, month, day, h, m, s, weekday (Mon = 0), local time.
    static func bleTime(_ date: Date) -> Data {
        let c = Calendar.current.dateComponents([.year, .month, .day, .hour, .minute, .second, .weekday], from: date)
        let y = UInt16(c.year!)
        return Data([UInt8(y & 0xFF), UInt8(y >> 8), UInt8(c.month!), UInt8(c.day!),
                     UInt8(c.hour!), UInt8(c.minute!), UInt8(c.second!), UInt8((c.weekday! + 5) % 7)])
    }
}

extension Data {
    var hex: String { map { String(format: "%02x", $0) }.joined() }
}
