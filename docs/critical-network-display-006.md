# Patch 006
DHCP client hardware address and selected offer validation; lease deadlines and periodic reacquisition using existing DISCOVER/REQUEST (not RFC T1 unicast renewal). Missing lease duration uses conservative 60 seconds. DNS rejects truncated, wrong opcode and mismatched echoed question responses; compressed questions are not supported. My Network shows lease remaining.

Runtime tests: VirtualBox NAT and bridged DHCP, short lease server, cable disconnect, static/automatic transitions, DNS A/AAAA and failover. Existing graphics and drivers unchanged. Rust build and VM testing pending.
