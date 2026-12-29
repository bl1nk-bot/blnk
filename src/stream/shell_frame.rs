// @CodeScene(disable:"Primitive Obsession")
//! Wire-frame encoding and decoding for pipe-based shell streams.

use prost::Message;

use crate::proto_generated::stream as wire;
use crate::protocol::swsp::{Frame, FrameFlags};
use crate::utils::error::BlnkError;

use super::StreamResult;
use super::shell::ShellCommand;

/// A typed shell-stream frame directionally decoded by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellFrame {
    Open(wire::ShellOpen),
    Input(wire::ShellInput),
    Output(wire::ShellOutput),
    Resize(wire::TerminalResize),
    Exit(wire::ShellExit),
    Error(wire::ShellError),
    Cancel(wire::ShellCancel),
    Fin,
}

/// Builds a shell open SYN frame.
pub fn encode_open_frame(stream_id: u32, command: &ShellCommand) -> StreamResult<Frame> {
    if stream_id == 0 {
        return Err(BlnkError::Stream("shell stream id must be non-zero".into()));
    }
    let message = wire::ShellOpen {
        r#type: "shell".into(),
        program: command.program().to_owned(),
        args: command.arguments().to_vec(),
        cwd: command.working_directory().to_string_lossy().into_owned(),
    };
    Ok(Frame::new(
        stream_id,
        FrameFlags::SYN | FrameFlags::DAT,
        message.encode_to_vec(),
    ))
}

/// Decodes a shell open SYN frame.
pub fn decode_open_frame(frame: &Frame) -> StreamResult<ShellCommand> {
    require_shell_frame(frame, true, false)?;
    let message = wire::ShellOpen::decode(frame.payload.as_slice())
        .map_err(|error| BlnkError::Protocol(format!("invalid shell open protobuf: {error}")))?;
    if message.r#type != "shell" || message.program.trim().is_empty() {
        return Err(BlnkError::Protocol("invalid shell open message".into()));
    }
    Ok(ShellCommand::new(message.program)
        .args(message.args)
        .cwd(message.cwd))
}

/// Builds a shell input frame. The final input frame carries FIN.
pub fn encode_input_frame(stream_id: u32, data: Vec<u8>, final_chunk: bool) -> StreamResult<Frame> {
    encode_data_message(stream_id, wire::ShellInput { data }, final_chunk)
}

/// Decodes a shell input frame.
pub fn decode_input_frame(frame: &Frame) -> StreamResult<wire::ShellInput> {
    decode_data_message(frame, "shell input")
}

/// Builds a terminal resize frame.
pub fn encode_resize_frame(stream_id: u32, cols: i32, rows: i32) -> StreamResult<Frame> {
    if cols <= 0 || rows <= 0 {
        return Err(BlnkError::Stream(
            "terminal dimensions must be positive".into(),
        ));
    }
    encode_data_message(stream_id, wire::TerminalResize { cols, rows }, false)
}

/// Decodes a terminal resize frame.
pub fn decode_resize_frame(frame: &Frame) -> StreamResult<wire::TerminalResize> {
    let resize: wire::TerminalResize = decode_data_message(frame, "terminal resize")?;
    if resize.cols <= 0 || resize.rows <= 0 {
        return Err(BlnkError::Protocol(
            "terminal dimensions must be positive".into(),
        ));
    }
    Ok(resize)
}

/// Builds one stdout/stderr output frame.
pub fn encode_output_frame(
    stream_id: u32,
    data: Vec<u8>,
    final_chunk: bool,
) -> StreamResult<Frame> {
    encode_data_message(stream_id, wire::ShellOutput { data }, final_chunk)
}

/// Decodes one stdout/stderr output frame.
pub fn decode_output_frame(frame: &Frame) -> StreamResult<wire::ShellOutput> {
    decode_data_message(frame, "shell output")
}

/// Builds a process-exit frame. Exit is terminal and always carries FIN.
pub fn encode_exit_frame(stream_id: u32, code: i32, signaled: bool) -> StreamResult<Frame> {
    encode_terminal_message(stream_id, wire::ShellExit { code, signaled })
}

/// Decodes a process-exit frame.
pub fn decode_exit_frame(frame: &Frame) -> StreamResult<wire::ShellExit> {
    decode_terminal_message(frame, "shell exit")
}

/// Builds a policy/process error frame. Errors are terminal and carry FIN.
pub fn encode_error_frame(stream_id: u32, message: impl Into<String>) -> StreamResult<Frame> {
    let message = message.into();
    if message.trim().is_empty() {
        return Err(BlnkError::Stream(
            "shell error message must not be empty".into(),
        ));
    }
    encode_terminal_message(stream_id, wire::ShellError { message })
}

/// Decodes a shell error frame.
pub fn decode_error_frame(frame: &Frame) -> StreamResult<wire::ShellError> {
    decode_terminal_message(frame, "shell error")
}

/// Builds a cancellation frame. Cancellation is terminal and carries FIN.
pub fn encode_cancel_frame(stream_id: u32) -> StreamResult<Frame> {
    encode_terminal_message(stream_id, wire::ShellCancel { requested: true })
}

/// Decodes a cancellation frame.
pub fn decode_cancel_frame(frame: &Frame) -> StreamResult<wire::ShellCancel> {
    let cancel: wire::ShellCancel = decode_terminal_message(frame, "shell cancellation")?;
    if !cancel.requested {
        return Err(BlnkError::Protocol(
            "shell cancellation must set requested=true".into(),
        ));
    }
    Ok(cancel)
}

fn encode_data_message<M: Message>(
    stream_id: u32,
    message: M,
    final_chunk: bool,
) -> StreamResult<Frame> {
    if stream_id == 0 {
        return Err(BlnkError::Stream("shell stream id must be non-zero".into()));
    }
    let flags = if final_chunk {
        FrameFlags::DAT | FrameFlags::FIN
    } else {
        FrameFlags::DAT | FrameFlags::MORE
    };
    Ok(Frame::new(stream_id, flags, message.encode_to_vec()))
}

fn encode_terminal_message<M: Message>(stream_id: u32, message: M) -> StreamResult<Frame> {
    if stream_id == 0 {
        return Err(BlnkError::Stream("shell stream id must be non-zero".into()));
    }
    Ok(Frame::new(
        stream_id,
        FrameFlags::DAT | FrameFlags::FIN,
        message.encode_to_vec(),
    ))
}

fn decode_data_message<M: Message + Default>(frame: &Frame, label: &str) -> StreamResult<M> {
    require_shell_frame(frame, false, false)?;
    M::decode(frame.payload.as_slice())
        .map_err(|error| BlnkError::Protocol(format!("invalid {label} protobuf: {error}")))
}

fn decode_terminal_message<M: Message + Default>(frame: &Frame, label: &str) -> StreamResult<M> {
    require_shell_frame(frame, false, true)?;
    M::decode(frame.payload.as_slice())
        .map_err(|error| BlnkError::Protocol(format!("invalid {label} protobuf: {error}")))
}

fn require_shell_frame(frame: &Frame, syn: bool, fin: bool) -> StreamResult<()> {
    if frame.stream_id == 0 || !frame.flags.is_dat() || frame.flags.is_syn() != syn {
        return Err(BlnkError::Protocol(
            "shell frame must be a non-control DAT frame with the expected SYN flag".into(),
        ));
    }
    if frame.flags.is_fin() != fin {
        return Err(BlnkError::Protocol(
            "shell frame has an invalid FIN flag".into(),
        ));
    }
    Ok(())
}
