import struct, sys

PCAP = r'C:\Users\abdul\AppData\Local\Temp\topwisdom-capture.pcapng'
data = open(PCAP, 'rb').read()
pos = 0
endian = '<'
ifaces = []  # linktypes
packets = []  # (time, iface, frame)
tsresol = {}

def u32(o, e=endian):
    return struct.unpack_from(e + 'I', data, o)[0]

while pos + 8 <= len(data):
    btype = u32(pos)
    if btype == 0x0A0D0D0A:
        # section header: determine endianness via byte-order magic at +8
        bom = data[pos+8:pos+12]
        endian = '<' if bom == b'\x4d\x3c\x2b\x1a' else '>'
        blen = u32(pos+4, endian)
        pos += blen
        continue
    blen = u32(pos+4, endian)
    body = pos + 8
    if btype == 1:  # IDB
        linktype = struct.unpack_from(endian + 'H', data, body)[0]
        ifaces.append(linktype)
        # options: find if_tsresol (code 9)
        opt = body + 8
        optend = pos + blen - 4
        res = 6
        while opt + 4 <= optend:
            code, olen = struct.unpack_from(endian + 'HH', data, opt)
            val = data[opt+4:opt+4+olen]
            if code == 9 and olen >= 1:
                res = val[0]
            opt += 4 + ((olen + 3) & ~3)
        tsresol[len(ifaces)-1] = res
    elif btype == 6:  # EPB
        iface, tsh, tsl, caplen, origlen = struct.unpack_from(endian + 'IIIII', data, body)
        ts = (tsh << 32) | tsl
        frame = data[body + 20: body + 20 + caplen]
        packets.append((ts, iface, frame))
    elif btype == 3:  # SPB
        origlen = u32(body)
        frame = data[body + 4: body + 4 + origlen]
        packets.append((0, 0, frame))
    elif btype == 2:  # obsolete PB
        iface, drops, tsh, tsl, caplen, origlen = struct.unpack_from(endian + 'HHIIII', data, body)
        ts = (tsh << 32) | tsl
        frame = data[body + 20: body + 20 + caplen]
        packets.append((ts, iface, frame))
    elif btype == 0x0A0D0D0A or blen == 0:
        break
    pos += blen

print('interfaces:', ifaces, 'tsresol:', tsresol, 'packets:', len(packets))

# decode ethernet/raw IP
def ip_tcp(frame, linktype):
    off = 0
    if linktype == 1:
        if len(frame) < 14:
            return None
        et = struct.unpack_from('>H', frame, 12)[0]
        if et == 0x0800:
            off = 14
        elif et == 0x8100:
            off = 18
            if struct.unpack_from('>H', frame, 16)[0] != 0x0800:
                return None
        else:
            # pktmon on a Wi-Fi adapter captures raw 802.11 frames with SNAP.
            snap = frame.find(b'\xaa\xaa\x03\x00\x00\x00\x08\x00', 0, 64)
            if snap < 0:
                return None
            off = snap + 8
    elif linktype in (101, 228, 12):
        et = 0x0800
    else:
        return None
    ip = frame[off:]
    if len(ip) < 20:
        return None
    ihl = (ip[0] & 0x0f) * 4
    if ip[9] != 6 or len(ip) < ihl + 20:
        return None
    total = struct.unpack_from('>H', ip, 2)[0]
    src = '.'.join(str(b) for b in ip[12:16])
    dst = '.'.join(str(b) for b in ip[16:20])
    tcp = ip[ihl:total]
    sp, dp, seq, ack = struct.unpack_from('>HHII', tcp, 0)
    doff = (tcp[12] >> 4) * 4
    flags = tcp[13]
    payload = tcp[doff:]
    return src, sp, dst, dp, seq, ack, flags, payload

convs = {}
for idx, (ts, iface, frame) in enumerate(packets):
    lt = ifaces[iface] if iface < len(ifaces) else 1
    d = ip_tcp(frame, lt)
    if not d:
        continue
    src, sp, dst, dp, seq, ack, flags, payload = d
    if 222 not in (sp, dp):
        continue
    # canonical conversation key: printer side identified by port 222
    if dp == 222:
        key = (dst, dp, src, sp)  # (server ip, server port, client ip, client port)
        direction = 'C->P'
    else:
        key = (src, sp, dst, dp)
        direction = 'P->C'
    convs.setdefault(key, []).append((ts, idx, direction, seq, ack, flags, payload))

def ts_to_sec(ts, iface):
    res = tsresol.get(iface, 6)
    if res & 0x80:
        return ts / (2 ** (res & 0x7f))
    return ts / (10 ** res)

print('conversations:', len(convs))
for key, segs in sorted(convs.items(), key=lambda kv: min(s[0] for s in kv[1])):
    sip, sport, cip, cport = key
    t0 = min(ts_to_sec(s[0], 0) for s in segs)
    print('\n=== conversation printer %s:%d client %s:%d : %d packets ===' % (sip, sport, cip, cport, len(segs)))
    # unique segments per direction
    bydir = {'C->P': {}, 'P->C': {}}
    for ts, idx, direction, seq, ack, flags, payload in segs:
        bydir[direction].setdefault((seq, payload), (ts, idx, flags))
    for direction in ('C->P', 'P->C'):
        items = bydir[direction]
        sym = [f for f in segs if f[2] == direction]
        syns = sum(1 for f in sym if f[5] & 0x02)
        rsts = sum(1 for f in sym if f[5] & 0x04)
        fins = sum(1 for f in sym if f[5] & 0x01)
        plen = sum(len(f[6]) for f in sym)
        print(' %s: packets=%d unique_payload_segments=%d payload_bytes=%d SYN=%d FIN=%d RST=%d' % (direction, len(sym), len(items), plen, syns, fins, rsts))
        # sort unique segments by seq and print those with payload
        sorted_segs = sorted(items.items(), key=lambda kv: kv[0][0])
        stream = bytearray()
        gaps = 0
        covered = None
        for (seq, payload), (ts, idx, flags) in sorted_segs:
            if not payload:
                continue
            if covered is None:
                stream += payload
                covered = seq + len(payload)
            else:
                if seq > covered:
                    gaps += 1
                    # insert marker? append anyway
                    stream += payload
                    covered = seq + len(payload)
                elif seq + len(payload) > covered:
                    stream += payload[covered - seq:]
                    covered = seq + len(payload)
        print('   reassembled %d bytes, gaps=%d' % (len(stream), gaps))
        # parse 50-byte frames
        i = 0
        fno = 0
        while i + 50 <= len(stream):
            op = int.from_bytes(stream[i:i+2], 'big')
            pl = int.from_bytes(stream[i+29:i+31], 'big')
            total = 50 + pl
            if pl > 1024 and op != 9:
                print('   [bad frame len %d at offset %d; remaining %s]' % (pl, i, bytes(stream[i:i+64]).hex(' ')))
                break
            if i + total > len(stream):
                print('   [frame %d op=%d needs %d bytes, have %d; partial %s]' % (fno, op, total, len(stream)-i, bytes(stream[i:i+64]).hex(' ')))
                break
            fr = stream[i:i+total]
            i += total
            fno += 1
            hdr = fr[:50]
            flag = hdr[12]
            b13 = int.from_bytes(hdr[13:15], 'big')
            b15 = hdr[15]
            b16 = hdr[16]
            info1 = int.from_bytes(hdr[19:23], 'big')
            info2 = int.from_bytes(hdr[23:27], 'big')
            namebytes = hdr[13:27]
            name = namebytes.split(b'\0')[0]
            print('   frame %d op=%d len=%d flag=%d b13..14=%d b15=%d b16=%d i1=%d i2=%d seq=%d payload=%d' % (
                fno, op, total, flag, b13, b15, b16, info1, info2,
                int.from_bytes(hdr[31:33], 'big'), pl))
            print('     hdr:', hdr.hex(' '))
            if pl:
                print('     payload:', fr[50:50+min(pl, 240)].hex(' '), ('...' if pl > 240 else ''))
                if op == 0:
                    pass
        if i < len(stream):
            print('   trailing %d bytes: %s' % (len(stream)-i, bytes(stream[i:i+80]).hex(' ')))
        # reset stream? each frame set done
