# List peripherals macOS already holds a connection to (they don't show up in scans).
import time
from CoreBluetooth import CBCentralManager, CBUUID
from Foundation import NSRunLoop, NSDate
m = CBCentralManager.alloc().initWithDelegate_queue_(None, None)
for _ in range(30):
    if m.state() == 5: break
    NSRunLoop.currentRunLoop().runUntilDate_(NSDate.dateWithTimeIntervalSinceNow_(0.2))
uuids = [CBUUID.UUIDWithString_(u) for u in ("180D", "180F", "be940000-7333-be46-b7ae-689e71722bd5")]
for p in m.retrieveConnectedPeripheralsWithServices_(uuids):
    print(p.name(), p.identifier().UUIDString(), p.state())
print("state", m.state())
