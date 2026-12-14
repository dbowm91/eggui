use eggui_control::{ControlOperation, set_control_operation_observer};
use eggui_core::metrics::{self, ControlOp};

/// Connect the ControlStore boundary to the process-wide metrics registry.
pub fn install() {
    set_control_operation_observer(record_operation);
}

fn record_operation(operation: ControlOperation) {
    let operation = match operation {
        ControlOperation::SessionLookup => ControlOp::SessionLookup,
        ControlOperation::AccountRead => ControlOp::AccountRead,
        ControlOperation::PermissionsRead => ControlOp::PermissionsRead,
        ControlOperation::PlacementRead => ControlOp::PlacementRead,
        ControlOperation::RateCharge => ControlOp::RateCharge,
        ControlOperation::SessionTouch => ControlOp::SessionTouch,
        ControlOperation::NodeRead => ControlOp::NodeRead,
        ControlOperation::WorkQueue => ControlOp::WorkQueue,
    };
    metrics::global().control_ops_total.inc(operation);
}
