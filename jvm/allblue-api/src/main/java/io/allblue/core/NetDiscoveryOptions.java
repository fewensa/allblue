package io.allblue.core;

import java.util.*;
import io.allblue.core.endpoint.TcpEndpoint;

public final class NetDiscoveryOptions {
    private final NetworkBinding bind;
    private final List<UdpProbeSpec> udpProbes;
    private final List<String> mdnsServiceTypes;
    private final List<TcpEndpoint> tcpCandidates;
    private final String mdnsDestination;

    private final boolean deduplicateResponses;
    private final boolean stopUdpOnFirstMatch;

    public NetDiscoveryOptions(NetworkBinding bind,
            List<UdpProbeSpec> udpProbes,
            List<String> mdnsServiceTypes,
            List<TcpEndpoint> tcpCandidates,
            String mdnsDestination) {
        this(bind, udpProbes, mdnsServiceTypes, tcpCandidates, mdnsDestination, true);
    }

    public NetDiscoveryOptions(NetworkBinding bind,
            List<UdpProbeSpec> udpProbes,
            List<String> mdnsServiceTypes,
            List<TcpEndpoint> tcpCandidates,
            String mdnsDestination,
            boolean deduplicateResponses) {
        this(bind, udpProbes, mdnsServiceTypes, tcpCandidates, mdnsDestination, deduplicateResponses, false);
    }

    public NetDiscoveryOptions(NetworkBinding bind, List<UdpProbeSpec> udpProbes,
            List<String> mdnsServiceTypes, List<TcpEndpoint> tcpCandidates,
            String mdnsDestination, boolean deduplicateResponses, boolean stopUdpOnFirstMatch) {
        this.deduplicateResponses = deduplicateResponses;
        this.stopUdpOnFirstMatch = stopUdpOnFirstMatch;

        this.bind = bind;
        this.udpProbes = Collections.unmodifiableList(new ArrayList<>(udpProbes));
        this.mdnsServiceTypes = Collections.unmodifiableList(new ArrayList<>(mdnsServiceTypes));
        this.tcpCandidates = Collections.unmodifiableList(new ArrayList<>(tcpCandidates));
        this.mdnsDestination = mdnsDestination;
    }

    public boolean deduplicateResponses() { return deduplicateResponses; }
    public boolean stopUdpOnFirstMatch() { return stopUdpOnFirstMatch; }
    public NetworkBinding bind() { return bind; }
    public List<UdpProbeSpec> udpProbes() { return udpProbes; }
    public List<String> mdnsServiceTypes() { return mdnsServiceTypes; }
    public List<TcpEndpoint> tcpCandidates() { return tcpCandidates; }
    public String mdnsDestination() { return mdnsDestination; }
}
