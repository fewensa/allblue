package io.allblue.kotlin

import io.allblue.core.BleProfile
import io.allblue.core.CustomFlowConfig
import io.allblue.core.FlowDecision
import io.allblue.core.WriteMode
import io.allblue.core.endpoint.BleEndpoint
import io.allblue.core.endpoint.ClassicEndpoint
import io.allblue.core.endpoint.SerialEndpoint
import io.allblue.core.endpoint.UsbEndpoint
import kotlin.time.Duration
import kotlin.time.toJavaDuration

/** Creates a [CustomFlowConfig] using an idiomatic Kotlin lambda parser. */
fun customFlowConfig(
    initialCredits: Int,
    initialMtu: Int,
    parser: (ByteArray) -> FlowDecision,
): CustomFlowConfig = CustomFlowConfig(initialCredits, initialMtu, CustomFlowConfig.FlowPacketParser(parser))

/** DSL builder for [BleEndpoint]. */
class BleEndpointDsl internal constructor(private val deviceId: String) {
    var profile: BleProfile = BleProfile.AUTO
    var serviceUuid: String? = null
    var writeUuid: String? = null
    var notifyUuid: String? = null
    var flowUuid: String? = null
    var writeWithResponse: Boolean? = null
    var writeMode: WriteMode = WriteMode.DEFAULT
    var preferredMtu: Int? = null
    var writeStallTimeout: Duration = Duration.ZERO
    var ivtFallbackOnCreditTimeout: Boolean = false
    var interChunkDelay: Duration = Duration.ZERO
    var profileCandidates: List<io.allblue.core.BleProfileCandidate> = emptyList()
    var overrideChunkSize: Int = 0
    var customFlow: CustomFlowConfig? = null
    var connectTimeout: Duration = Duration.ZERO
    var ringCapacity: Int = 0

    fun customFlow(
        initialCredits: Int,
        initialMtu: Int,
        parser: (ByteArray) -> FlowDecision,
    ) {
        customFlow = customFlowConfig(initialCredits, initialMtu, parser)
    }

    internal fun build(): BleEndpoint {
        val builder = BleEndpoint.builder(deviceId)
            .profile(profile)
            .serviceUuid(serviceUuid)
            .writeUuid(writeUuid)
            .notifyUuid(notifyUuid)
            .flowUuid(flowUuid)
            .writeMode(writeMode)
            .preferredMtu(preferredMtu)
            .writeStallTimeout(writeStallTimeout.toJavaDuration())
            .ivtFallbackOnCreditTimeout(ivtFallbackOnCreditTimeout)
            .interChunkDelay(interChunkDelay.toJavaDuration())
            .profileCandidates(profileCandidates)
            .overrideChunkSize(overrideChunkSize)
            .customFlow(customFlow)
            .connectTimeout(connectTimeout.toJavaDuration())
            .ringCapacity(ringCapacity)
        writeWithResponse?.let { builder.writeWithResponse(it) }
        return builder.build()
    }
}

/** Builds a [BleEndpoint] using Kotlin DSL syntax. */
fun bleEndpoint(deviceId: String, block: BleEndpointDsl.() -> Unit = {}): BleEndpoint =
    BleEndpointDsl(deviceId).apply(block).build()

/** DSL builder for [ClassicEndpoint]. */
class ClassicEndpointDsl internal constructor(private val deviceId: String) {
    var sppUuid: String? = null
    var rfcommChannel: Int? = null
    var mfiProtocol: String? = null
    var secure: Boolean = true
    var connectTimeout: Duration = Duration.ZERO
    var ringCapacity: Int = 0

    internal fun build(): ClassicEndpoint = ClassicEndpoint.builder(deviceId)
        .sppUuid(sppUuid)
        .rfcommChannel(rfcommChannel)
        .mfiProtocol(mfiProtocol)
        .secure(secure)
        .connectTimeout(connectTimeout.toJavaDuration())
        .ringCapacity(ringCapacity)
        .build()
}

/** Builds a [ClassicEndpoint] using Kotlin DSL syntax. */
fun classicEndpoint(deviceId: String, block: ClassicEndpointDsl.() -> Unit = {}): ClassicEndpoint =
    ClassicEndpointDsl(deviceId).apply(block).build()

/** DSL builder for [UsbEndpoint]. */
class UsbEndpointDsl internal constructor(
    private val vid: Int,
    private val pid: Int,
) {
    var deviceId: String? = null
    var configurationValue: Int? = null
    var alternateSetting: Int? = null
    var detachKernelDriver: Boolean? = null
    var serialNumber: String? = null
    var interfaceNumber: Int = -1
    var inEndpoint: Int = -1
    var outEndpoint: Int = -1
    var backend: UsbEndpoint.Backend = UsbEndpoint.Backend.AUTO
    var openTimeout: Duration = Duration.ZERO
    var ringCapacity: Int = 0

    internal fun build(): UsbEndpoint = UsbEndpoint.builder(vid, pid)
        .deviceId(deviceId)
        .configurationValue(configurationValue)
        .alternateSetting(alternateSetting)
        .detachKernelDriver(detachKernelDriver)
        .serialNumber(serialNumber)
        .interfaceNumber(interfaceNumber)
        .inEndpoint(inEndpoint)
        .outEndpoint(outEndpoint)
        .backend(backend)
        .openTimeout(openTimeout.toJavaDuration())
        .ringCapacity(ringCapacity)
        .build()
}

/** Builds a [UsbEndpoint] using Kotlin DSL syntax. */
fun usbEndpoint(vid: Int, pid: Int, block: UsbEndpointDsl.() -> Unit = {}): UsbEndpoint =
    UsbEndpointDsl(vid, pid).apply(block).build()

/** DSL builder for [SerialEndpoint]. */
class SerialEndpointDsl internal constructor(private val path: String) {
    var baudRate: Int = 115200
    var dataBits: Int = 8
    var parity: SerialEndpoint.Parity = SerialEndpoint.Parity.NONE
    var stopBits: SerialEndpoint.StopBits = SerialEndpoint.StopBits.ONE
    var flowControl: SerialEndpoint.FlowControl = SerialEndpoint.FlowControl.NONE
    var vid: Int = 0
    var pid: Int = 0
    var ringCapacity: Int = 0

    internal fun build(): SerialEndpoint = SerialEndpoint.builder(path)
        .baudRate(baudRate)
        .dataBits(dataBits)
        .parity(parity)
        .stopBits(stopBits)
        .flowControl(flowControl)
        .vid(vid)
        .pid(pid)
        .ringCapacity(ringCapacity)
        .build()
}

/** Builds a [SerialEndpoint] using Kotlin DSL syntax. */
fun serialEndpoint(path: String, block: SerialEndpointDsl.() -> Unit = {}): SerialEndpoint =
    SerialEndpointDsl(path).apply(block).build()
