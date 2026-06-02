<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import {
  Activity,
  Cable,
  CircleAlert,
  CircleCheck,
  Clock3,
  Database,
  Pause,
  Play,
  Power,
  RefreshCw,
  Router,
  Unplug,
} from "@lucide/vue";
import {
  decodeRegisters,
  formatRegisterHex,
  type RegisterDataType,
  type WordOrder,
} from "./modbusDecode";

type ModbusArea = "coils" | "discreteInputs" | "holdingRegisters" | "inputRegisters";

interface ModbusStatus {
  connected: boolean;
  endpoint: string | null;
  unitId: number | null;
  timeoutMs: number | null;
}

interface ReadResponse {
  area: ModbusArea;
  start: number;
  quantity: number;
  bits: boolean[] | null;
  registers: number[] | null;
  elapsedMs: number;
  timestamp: string;
  status: ModbusStatus;
}

const areaOptions: Array<{ label: string; value: ModbusArea; code: string; limit: number }> = [
  { label: "Coils", value: "coils", code: "01", limit: 2000 },
  { label: "Discrete Inputs", value: "discreteInputs", code: "02", limit: 2000 },
  { label: "Holding Registers", value: "holdingRegisters", code: "03", limit: 125 },
  { label: "Input Registers", value: "inputRegisters", code: "04", limit: 125 },
];

const dataTypes: RegisterDataType[] = ["uint16", "int16", "uint32", "int32", "float32"];
const wordOrders: Array<{ label: string; value: WordOrder }> = [
  { label: "AB/CD", value: "ABCD" },
  { label: "CD/AB", value: "CDAB" },
];

const connection = reactive({
  host: "127.0.0.1",
  port: 502,
  unitId: 1,
  timeoutMs: 2000,
});

const readForm = reactive({
  area: "holdingRegisters" as ModbusArea,
  start: 0,
  quantity: 10,
});

const view = reactive({
  dataType: "uint16" as RegisterDataType,
  wordOrder: "ABCD" as WordOrder,
});

const status = ref<ModbusStatus>({
  connected: false,
  endpoint: null,
  unitId: null,
  timeoutMs: null,
});
const lastRead = ref<ReadResponse | null>(null);
const busy = ref(false);
const reading = ref(false);
const errorMessage = ref("");
const infoMessage = ref("Ready");
const polling = ref(false);
const pollIntervalMs = ref(1000);
const toast = reactive({
  visible: false,
  kind: "info" as "info" | "success" | "error",
  message: "",
});
let pollTimer: number | undefined;
let toastTimer: number | undefined;

const selectedArea = computed(() => areaOptions.find((option) => option.value === readForm.area)!);
const isRegisterArea = computed(
  () => readForm.area === "holdingRegisters" || readForm.area === "inputRegisters",
);
const hasRegisterResult = computed(() => Boolean(lastRead.value?.registers?.length));
const hasBitResult = computed(() => Boolean(lastRead.value?.bits?.length));
const lastReadTime = computed(() => {
  if (!lastRead.value) return "--";
  const millis = Number(lastRead.value.timestamp);
  if (!Number.isFinite(millis)) return "--";
  return new Date(millis).toLocaleTimeString();
});
const decodedRows = computed(() => {
  if (!lastRead.value?.registers) return [];
  return decodeRegisters(lastRead.value.registers, view.dataType, view.wordOrder).map((row) => ({
    ...row,
    address: lastRead.value!.start + row.addressOffset,
    registerText: row.registers.map(formatRegisterHex).join(" "),
  }));
});
const bitRows = computed(() => {
  if (!lastRead.value?.bits) return [];
  return lastRead.value.bits.map((value, index) => ({
    address: lastRead.value!.start + index,
    value,
  }));
});

onMounted(() => {
  refreshStatus();
});

onBeforeUnmount(() => {
  stopPolling();
  clearToastTimer();
});

watch(polling, (enabled) => {
  if (enabled) {
    startPolling();
  } else {
    stopPolling();
  }
});

watch(pollIntervalMs, () => {
  if (polling.value) {
    startPolling();
  }
});

watch(
  () => readForm.area,
  () => {
    if (readForm.quantity > selectedArea.value.limit) {
      readForm.quantity = selectedArea.value.limit;
    }
  },
);

async function refreshStatus() {
  try {
    status.value = await invoke<ModbusStatus>("get_modbus_status");
  } catch (error) {
    showError(error);
  }
}

async function connect() {
  errorMessage.value = "";
  busy.value = true;
  try {
    await invoke<ModbusStatus>("connect_modbus_tcp", {
      host: connection.host,
      port: Number(connection.port),
      unitId: Number(connection.unitId),
      timeoutMs: Number(connection.timeoutMs),
    });

    const response = await invoke<ReadResponse>("read_modbus_range", {
      area: readForm.area,
      start: Number(readForm.start),
      quantity: Number(readForm.quantity),
    });
    lastRead.value = response;
    status.value = response.status;
    infoMessage.value = `Connected to ${status.value.endpoint}`;
    showToast(`Connected to ${status.value.endpoint}`, "success");
  } catch (error) {
    polling.value = false;
    await forceDisconnect();
    showError(error);
  } finally {
    busy.value = false;
  }
}

async function disconnect() {
  errorMessage.value = "";
  busy.value = true;
  polling.value = false;
  try {
    status.value = await invoke<ModbusStatus>("disconnect_modbus_tcp");
    infoMessage.value = "Disconnected";
    showToast("Disconnected", "info");
  } catch (error) {
    status.value = disconnectedStatus();
    showError(error);
  } finally {
    busy.value = false;
  }
}

async function readOnce({ silent = false } = {}) {
  if (!status.value.connected || reading.value) return;

  errorMessage.value = "";
  reading.value = true;
  try {
    const response = await invoke<ReadResponse>("read_modbus_range", {
      area: readForm.area,
      start: Number(readForm.start),
      quantity: Number(readForm.quantity),
    });
    lastRead.value = response;
    status.value = response.status;
    infoMessage.value = `Read ${response.quantity} values in ${response.elapsedMs} ms`;
  } catch (error) {
    const message = String(error);
    if (shouldDisconnectAfterReadError(message)) {
      await forceDisconnect();
    }
    if (!silent) showError(message);
    if (silent) {
      errorMessage.value = message;
      showToast(message, "error");
    }
    polling.value = false;
  } finally {
    reading.value = false;
  }
}

function startPolling() {
  stopPolling();
  if (!status.value.connected) {
    polling.value = false;
    return;
  }

  pollTimer = window.setInterval(() => {
    readOnce({ silent: true });
  }, Math.max(250, Number(pollIntervalMs.value)));
}

function stopPolling() {
  if (pollTimer !== undefined) {
    window.clearInterval(pollTimer);
    pollTimer = undefined;
  }
}

function showError(error: unknown) {
  const message = String(error);
  errorMessage.value = message;
  infoMessage.value = "Error";
  showToast(message, "error");
}

function showToast(message: string, kind: "info" | "success" | "error" = "info") {
  clearToastTimer();
  toast.message = message;
  toast.kind = kind;
  toast.visible = true;
  toastTimer = window.setTimeout(() => {
    toast.visible = false;
  }, 3600);
}

function clearToastTimer() {
  if (toastTimer !== undefined) {
    window.clearTimeout(toastTimer);
    toastTimer = undefined;
  }
}

async function forceDisconnect() {
  try {
    status.value = await invoke<ModbusStatus>("disconnect_modbus_tcp");
  } catch {
    status.value = disconnectedStatus();
  }
}

function disconnectedStatus(): ModbusStatus {
  return {
    connected: false,
    endpoint: null,
    unitId: null,
    timeoutMs: null,
  };
}

function shouldDisconnectAfterReadError(message: string) {
  return (
    message.includes("timed out") ||
    message.includes("No active") ||
    message.includes("failed") ||
    message.includes("not available")
  );
}
</script>

<template>
  <main class="shell">
    <header class="topbar">
      <div class="brand">
        <div class="brand-mark">
          <Router :size="24" />
        </div>
        <div>
          <h1>Modbus TCP Studio</h1>
          <span>Zero-based addressing</span>
        </div>
      </div>

      <div class="status-strip">
        <div class="status-pill" :class="{ online: status.connected }">
          <CircleCheck v-if="status.connected" :size="18" />
          <CircleAlert v-else :size="18" />
          <span>{{ status.connected ? "Online" : "Offline" }}</span>
        </div>
        <div class="metric">
          <span>Endpoint</span>
          <strong>{{ status.endpoint ?? "No session" }}</strong>
        </div>
        <div class="metric">
          <span>Unit</span>
          <strong>{{ status.unitId ?? "--" }}</strong>
        </div>
        <div class="metric">
          <span>Last read</span>
          <strong>{{ lastReadTime }}</strong>
        </div>
      </div>
    </header>

    <section class="workspace">
      <aside class="control-panel">
        <section class="panel">
          <div class="panel-title">
            <Cable :size="18" />
            <h2>Connection</h2>
          </div>

          <label>
            <span>Host</span>
            <input v-model.trim="connection.host" autocomplete="off" />
          </label>

          <div class="field-grid">
            <label>
              <span>Port</span>
              <input v-model.number="connection.port" type="number" min="1" max="65535" />
            </label>
            <label>
              <span>Unit ID</span>
              <input v-model.number="connection.unitId" type="number" min="0" max="255" />
            </label>
          </div>

          <label>
            <span>Timeout</span>
            <input v-model.number="connection.timeoutMs" type="number" min="100" max="30000" step="100" />
          </label>

          <div class="button-row">
            <button class="primary" :disabled="busy || status.connected" @click="connect">
              <Power :size="17" />
              Connect
            </button>
            <button :disabled="busy || !status.connected" @click="disconnect">
              <Unplug :size="17" />
              Disconnect
            </button>
          </div>
        </section>

        <section class="panel">
          <div class="panel-title">
            <Database :size="18" />
            <h2>Read Range</h2>
          </div>

          <label>
            <span>Function</span>
            <select v-model="readForm.area">
              <option v-for="option in areaOptions" :key="option.value" :value="option.value">
                {{ option.code }} · {{ option.label }}
              </option>
            </select>
          </label>

          <div class="field-grid">
            <label>
              <span>Start</span>
              <input v-model.number="readForm.start" type="number" min="0" max="65535" />
            </label>
            <label>
              <span>Quantity</span>
              <input v-model.number="readForm.quantity" type="number" min="1" :max="selectedArea.limit" />
            </label>
          </div>

          <div v-if="isRegisterArea" class="field-grid">
            <label>
              <span>Type</span>
              <select v-model="view.dataType">
                <option v-for="type in dataTypes" :key="type" :value="type">{{ type }}</option>
              </select>
            </label>
            <label>
              <span>Word Order</span>
              <select v-model="view.wordOrder">
                <option v-for="order in wordOrders" :key="order.value" :value="order.value">
                  {{ order.label }}
                </option>
              </select>
            </label>
          </div>

          <button class="primary wide" :disabled="!status.connected || reading" @click="readOnce()">
            <RefreshCw :class="{ spin: reading }" :size="17" />
            Read
          </button>
        </section>

        <section class="panel compact-panel">
          <div class="panel-title">
            <Clock3 :size="18" />
            <h2>Polling</h2>
          </div>
          <label class="toggle-row">
            <span>Auto refresh</span>
            <input v-model="polling" type="checkbox" :disabled="!status.connected" />
          </label>
          <label>
            <span>Interval</span>
            <input v-model.number="pollIntervalMs" type="number" min="250" max="60000" step="250" />
          </label>
        </section>
      </aside>

      <section class="data-panel">
        <div class="data-toolbar">
          <div>
            <span class="eyebrow">{{ selectedArea.code }} · {{ selectedArea.label }}</span>
            <h2>{{ isRegisterArea ? view.dataType : "boolean" }}</h2>
          </div>
          <div class="toolbar-actions">
            <span class="readout">
              <Activity :size="16" />
              {{ lastRead?.elapsedMs ?? "--" }} ms
            </span>
            <span class="readout">
              <component :is="polling ? Pause : Play" :size="16" />
              {{ polling ? `${pollIntervalMs} ms` : "Manual" }}
            </span>
          </div>
        </div>

        <div v-if="hasRegisterResult" class="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Address</th>
                <th>Raw</th>
                <th>Decoded</th>
                <th>Hex</th>
                <th>Binary</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="row in decodedRows" :key="`${row.address}-${row.registerText}`">
                <td>{{ row.address }}</td>
                <td class="mono">{{ row.registerText }}</td>
                <td class="value-cell">{{ row.value }}</td>
                <td class="mono">{{ row.hex }}</td>
                <td class="mono binary-cell">{{ row.binary }}</td>
              </tr>
            </tbody>
          </table>
        </div>

        <div v-else-if="hasBitResult" class="bit-grid">
          <div v-for="row in bitRows" :key="row.address" class="bit-cell" :class="{ active: row.value }">
            <span>{{ row.address }}</span>
            <strong>{{ row.value ? "ON" : "OFF" }}</strong>
            <em>{{ row.value ? "1" : "0" }}</em>
          </div>
        </div>

        <div v-else class="empty-state">
          <Database :size="38" />
          <h2>No data</h2>
        </div>
      </section>
    </section>

    <footer class="footer">
      <span>{{ infoMessage }}</span>
      <span>{{ selectedArea.label }} · 1-{{ selectedArea.limit }}</span>
    </footer>

    <Transition name="toast">
      <div v-if="toast.visible" class="toast" :class="toast.kind" role="status" aria-live="polite">
        <CircleAlert v-if="toast.kind === 'error'" :size="18" />
        <CircleCheck v-else-if="toast.kind === 'success'" :size="18" />
        <Activity v-else :size="18" />
        <span>{{ toast.message }}</span>
      </div>
    </Transition>
  </main>
</template>

<style scoped>
.shell {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr) auto;
  row-gap: 20px;
  height: 100vh;
  min-height: 0;
  overflow: hidden;
  padding: 24px;
  color: #e5edf6;
  background:
    linear-gradient(135deg, rgba(15, 23, 42, 0.98), rgba(13, 18, 27, 0.98)),
    radial-gradient(circle at top left, rgba(20, 184, 166, 0.22), transparent 36%);
}

.topbar,
.workspace,
.footer {
  width: min(1280px, 100%);
  margin: 0 auto;
}

.topbar {
  display: grid;
  grid-template-columns: 340px minmax(0, 1fr);
  gap: 20px;
  align-items: stretch;
}

.brand,
.status-strip,
.panel,
.data-panel,
.footer {
  border: 1px solid rgba(148, 163, 184, 0.18);
  background: rgba(15, 23, 42, 0.78);
  box-shadow: 0 18px 50px rgba(2, 6, 23, 0.28);
  backdrop-filter: blur(18px);
}

.brand {
  display: flex;
  min-width: 0;
  min-height: 108px;
  align-items: center;
  gap: 14px;
  padding: 16px 18px;
  border-radius: 8px;
}

.brand-mark {
  display: grid;
  width: 48px;
  height: 48px;
  place-items: center;
  border-radius: 8px;
  color: #0f172a;
  background: #5eead4;
}

h1,
h2,
p {
  margin: 0;
}

h1 {
  font-size: 22px;
  line-height: 1.1;
}

.brand span,
.metric span,
.eyebrow,
label span,
.footer,
.readout {
  color: #94a3b8;
  font-size: 12px;
  letter-spacing: 0;
}

.status-strip {
  display: grid;
  grid-template-columns: auto repeat(3, minmax(120px, 1fr));
  gap: 12px;
  align-items: center;
  min-height: 108px;
  padding: 14px;
  border-radius: 8px;
}

.status-pill,
.readout {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.status-pill {
  justify-content: center;
  min-height: 38px;
  padding: 0 14px;
  border-radius: 999px;
  color: #fecaca;
  background: rgba(127, 29, 29, 0.42);
}

.status-pill.online {
  color: #bbf7d0;
  background: rgba(20, 83, 45, 0.5);
}

.metric {
  min-width: 0;
}

.metric strong {
  display: block;
  overflow: hidden;
  margin-top: 4px;
  color: #f8fafc;
  font-size: 15px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.workspace {
  display: grid;
  grid-template-columns: 340px minmax(0, 1fr);
  gap: 20px;
  min-height: 0;
  overflow: hidden;
}

.control-panel {
  display: grid;
  gap: 14px;
  align-content: start;
  min-height: 0;
  overflow: auto;
  scrollbar-width: thin;
}

.panel,
.data-panel {
  border-radius: 8px;
}

.panel {
  display: grid;
  gap: 14px;
  padding: 18px;
}

.compact-panel {
  gap: 12px;
}

.panel-title,
.data-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.panel-title {
  justify-content: flex-start;
  color: #cbd5e1;
}

.panel-title h2,
.data-toolbar h2,
.empty-state h2 {
  font-size: 16px;
  line-height: 1.2;
}

label {
  display: grid;
  gap: 7px;
}

.field-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 10px;
}

input,
select,
button {
  width: 100%;
  min-width: 0;
  min-height: 40px;
  border: 1px solid rgba(148, 163, 184, 0.2);
  border-radius: 6px;
  font: inherit;
}

input,
select {
  padding: 0 11px;
  color: #f8fafc;
  background: rgba(2, 6, 23, 0.42);
  outline: none;
}

input:focus,
select:focus {
  border-color: #2dd4bf;
  box-shadow: 0 0 0 3px rgba(45, 212, 191, 0.12);
}

.button-row {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}

button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 0 14px;
  color: #cbd5e1;
  background: rgba(30, 41, 59, 0.9);
  cursor: pointer;
  transition:
    transform 0.18s ease,
    border-color 0.18s ease,
    background 0.18s ease;
}

button:hover:not(:disabled) {
  border-color: rgba(45, 212, 191, 0.55);
  transform: translateY(-1px);
}

button:disabled {
  cursor: not-allowed;
  opacity: 0.52;
}

.primary {
  color: #06221f;
  border-color: rgba(94, 234, 212, 0.7);
  background: #5eead4;
}

.wide {
  margin-top: 2px;
}

.toggle-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.toggle-row input {
  width: 42px;
  min-height: 24px;
  accent-color: #2dd4bf;
}

.data-panel {
  display: flex;
  min-height: 0;
  overflow: hidden;
  padding: 0;
  flex-direction: column;
}

.data-toolbar {
  min-height: 82px;
  padding: 18px 20px;
  border-bottom: 1px solid rgba(148, 163, 184, 0.16);
}

.data-toolbar h2 {
  margin-top: 4px;
  font-size: 24px;
}

.toolbar-actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 8px;
}

.readout {
  min-height: 34px;
  padding: 0 11px;
  border: 1px solid rgba(148, 163, 184, 0.16);
  border-radius: 999px;
  background: rgba(2, 6, 23, 0.28);
}

.table-wrap {
  flex: 1;
  min-height: 0;
  overflow: auto;
}

table {
  width: 100%;
  border-collapse: collapse;
}

th,
td {
  padding: 13px 18px;
  border-bottom: 1px solid rgba(148, 163, 184, 0.12);
  text-align: left;
}

th {
  position: sticky;
  top: 0;
  z-index: 1;
  color: #94a3b8;
  font-size: 12px;
  font-weight: 600;
  background: rgba(15, 23, 42, 0.96);
}

td {
  color: #dbeafe;
  font-size: 14px;
}

.mono {
  font-family: "SFMono-Regular", Consolas, monospace;
  color: #a7f3d0;
}

.binary-cell {
  min-width: 240px;
  white-space: nowrap;
}

.value-cell {
  color: #f8fafc;
  font-size: 17px;
  font-weight: 650;
}

.bit-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(112px, 1fr));
  align-content: start;
  flex: 1;
  gap: 10px;
  min-height: 0;
  overflow: auto;
  padding: 20px;
}

.bit-cell {
  display: grid;
  gap: 8px;
  min-height: 76px;
  padding: 13px;
  border: 1px solid rgba(148, 163, 184, 0.15);
  border-radius: 8px;
  background: rgba(2, 6, 23, 0.32);
}

.bit-cell span {
  color: #94a3b8;
  font-size: 12px;
}

.bit-cell strong {
  color: #cbd5e1;
  font-size: 18px;
}

.bit-cell em {
  width: fit-content;
  min-width: 26px;
  padding: 2px 8px;
  border-radius: 999px;
  color: #94a3b8;
  background: rgba(15, 23, 42, 0.75);
  font-family: "SFMono-Regular", Consolas, monospace;
  font-size: 12px;
  font-style: normal;
}

.bit-cell.active {
  border-color: rgba(45, 212, 191, 0.6);
  background: rgba(20, 184, 166, 0.14);
}

.bit-cell.active strong {
  color: #5eead4;
}

.bit-cell.active em {
  color: #06221f;
  background: #5eead4;
}

.empty-state {
  display: grid;
  flex: 1;
  min-height: 0;
  place-items: center;
  align-content: center;
  gap: 12px;
  color: #64748b;
}

.footer {
  display: flex;
  justify-content: space-between;
  gap: 16px;
  padding: 12px 16px;
  border-radius: 8px;
}

.footer.danger {
  color: #fecaca;
  border-color: rgba(248, 113, 113, 0.35);
  background: rgba(127, 29, 29, 0.24);
}

.toast {
  position: fixed;
  top: 24px;
  right: 24px;
  z-index: 20;
  display: inline-flex;
  align-items: center;
  max-width: min(420px, calc(100vw - 32px));
  gap: 10px;
  padding: 13px 16px;
  border: 1px solid rgba(148, 163, 184, 0.2);
  border-radius: 8px;
  color: #e5edf6;
  background: rgba(15, 23, 42, 0.95);
  box-shadow: 0 18px 50px rgba(2, 6, 23, 0.42);
  backdrop-filter: blur(18px);
}

.toast span {
  overflow-wrap: anywhere;
  font-size: 14px;
  line-height: 1.35;
}

.toast.error {
  color: #fecaca;
  border-color: rgba(248, 113, 113, 0.45);
  background: rgba(69, 10, 10, 0.95);
}

.toast.success {
  color: #bbf7d0;
  border-color: rgba(74, 222, 128, 0.42);
  background: rgba(5, 46, 22, 0.95);
}

.toast.info {
  color: #bfdbfe;
  border-color: rgba(96, 165, 250, 0.38);
  background: rgba(15, 23, 42, 0.95);
}

.toast-enter-active,
.toast-leave-active {
  transition:
    opacity 0.22s ease,
    transform 0.22s ease;
}

.toast-enter-from,
.toast-leave-to {
  opacity: 0;
  transform: translateY(-8px);
}

.spin {
  animation: spin 1s linear infinite;
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

@media (max-width: 980px) {
  .topbar,
  .workspace {
    grid-template-columns: 1fr;
  }

  .topbar {
    align-items: stretch;
  }

  .brand {
    min-width: 0;
  }

  .status-strip {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .workspace {
    display: grid;
  }
}

@media (max-width: 620px) {
  .shell {
    padding: 14px;
  }

  .status-strip,
  .field-grid,
  .button-row {
    grid-template-columns: 1fr;
  }

  .data-toolbar,
  .footer {
    align-items: flex-start;
    flex-direction: column;
  }

  .toast {
    top: 14px;
    right: 14px;
    left: 14px;
    max-width: none;
  }
}
</style>

<style>
:root {
  font-family:
    Inter, ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
  color: #e5edf6;
  background: #0f172a;
  font-synthesis: none;
  text-rendering: optimizeLegibility;
  -webkit-font-smoothing: antialiased;
  -moz-osx-font-smoothing: grayscale;
  -webkit-text-size-adjust: 100%;
}

* {
  box-sizing: border-box;
}

body {
  margin: 0;
  overflow: hidden;
}

html,
body,
#app {
  height: 100%;
}
</style>
