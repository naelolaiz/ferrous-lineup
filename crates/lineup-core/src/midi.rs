//! MIDI messages: the bytes keyboards, synths and studios send each other.
//!
//! MIDI (Musical Instrument Digital Interface) is from 1983, and it is
//! still how every keyboard talks to every computer. A message is a
//! *status* byte, which says what kind of message it is and on which of
//! 16 channels, followed by one or two *data* bytes. Status bytes have
//! their top bit set (128 and up); data bytes do not (0 to 127). That is
//! why a MIDI note or velocity is never more than 127.
//!
//! Ferrous Lineup reads note messages and the sustain pedal. Everything
//! else (knobs, other pedals, pitch bends, clock) is ignored. It also
//! sends program changes, which choose the instrument a channel plays
//! (see [`crate::general_midi`]).

use crate::Note;

/// The MIDI channel that General MIDI keeps for drums: channel 10, which
/// is 9 when counted from 0 as the bytes do.
pub const DRUM_CHANNEL: u8 = 9;

/// A message Ferrous Lineup sends or reads. `channel` is 0 to 15 (shown to
/// people as 1 to 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MidiMessage {
    NoteOn {
        channel: u8,
        pitch: Note,
        /// How hard the key was struck, 1 to 127.
        velocity: u8,
    },
    NoteOff {
        channel: u8,
        pitch: Note,
    },
    /// From now on, `channel` plays General MIDI program `program`, 0 to
    /// 127. Only sent, never read: a keyboard choosing its own sound does
    /// not change the channel it plays.
    ProgramChange {
        channel: u8,
        program: u8,
    },
    /// The sustain pedal went down or came up. While it is down, keys let
    /// go of keep sounding, as on a piano, until it comes up.
    Sustain {
        channel: u8,
        down: bool,
    },
}

/// The bytes of one message: two or three of them, as a slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiBytes {
    bytes: [u8; 3],
    len: usize,
}

impl std::ops::Deref for MidiBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

/// The kinds of message, as the top four bits of the status byte.
const NOTE_OFF: u8 = 0x80;
const NOTE_ON: u8 = 0x90;
const CONTROL_CHANGE: u8 = 0xB0;
const PROGRAM_CHANGE: u8 = 0xC0;

/// The controller number of the sustain pedal (the "damper pedal").
pub const SUSTAIN_PEDAL: u8 = 64;

/// A controller value from here up is "on": a pedal is down from halfway.
const PEDAL_DOWN: u8 = 64;

/// The bytes that tell every note on `channel` to stop: control change
/// 123, "All Notes Off". Sent on all 16 channels before a port is let go,
/// in case a note-off was lost on the way.
pub fn all_notes_off(channel: u8) -> [u8; 3] {
    [CONTROL_CHANGE | (channel & 0x0F), 123, 0]
}

impl MidiMessage {
    /// Reads a message from its bytes, or `None` for anything that is not
    /// a complete note message or a move of the sustain pedal.
    ///
    /// A note-on with velocity 0 is a note-off. Many keyboards send that
    /// instead of a real note-off, because a stream of note-ons can leave
    /// out the repeated status byte ("running status") and so save time
    /// on the slow cable of 1983.
    ///
    /// A sustain pedal sends a control change, controller 64, with a value
    /// from 0 (up) to 127 (all the way down). Pedals that are only on or
    /// off send 0 and 127; pedals that send the values in between count
    /// as down from 64, as the MIDI standard says.
    pub fn parse(bytes: &[u8]) -> Option<MidiMessage> {
        let [status, first, second, ..] = *bytes else {
            return None;
        };
        // Data bytes have the top bit clear; anything else is malformed.
        if first > 127 || second > 127 {
            return None;
        }
        let channel = status & 0x0F;
        let pitch = Note::new(first);
        match status & 0xF0 {
            NOTE_ON if second > 0 => Some(MidiMessage::NoteOn {
                channel,
                pitch,
                velocity: second,
            }),
            NOTE_ON | NOTE_OFF => Some(MidiMessage::NoteOff { channel, pitch }),
            CONTROL_CHANGE if first == SUSTAIN_PEDAL => Some(MidiMessage::Sustain {
                channel,
                down: second >= PEDAL_DOWN,
            }),
            _ => None,
        }
    }

    /// The bytes of the message, ready to send: three for a note or the
    /// pedal, two for a program change.
    pub fn bytes(self) -> MidiBytes {
        let (bytes, len) = match self {
            MidiMessage::NoteOn {
                channel,
                pitch,
                velocity,
            } => (
                [
                    NOTE_ON | (channel & 0x0F),
                    pitch.midi(),
                    velocity.clamp(1, 127),
                ],
                3,
            ),
            // Velocity 64 is the usual "no particular speed" for a release.
            MidiMessage::NoteOff { channel, pitch } => {
                ([NOTE_OFF | (channel & 0x0F), pitch.midi(), 64], 3)
            }
            MidiMessage::ProgramChange { channel, program } => {
                ([PROGRAM_CHANGE | (channel & 0x0F), program & 0x7F, 0], 2)
            }
            MidiMessage::Sustain { channel, down } => (
                [
                    CONTROL_CHANGE | (channel & 0x0F),
                    SUSTAIN_PEDAL,
                    if down { 127 } else { 0 },
                ],
                3,
            ),
        };
        MidiBytes { bytes, len }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_on_and_off() {
        assert_eq!(
            MidiMessage::parse(&[0x90, 60, 100]),
            Some(MidiMessage::NoteOn {
                channel: 0,
                pitch: Note::C4,
                velocity: 100
            })
        );
        assert_eq!(
            MidiMessage::parse(&[0x83, 69, 40]),
            Some(MidiMessage::NoteOff {
                channel: 3,
                pitch: Note::A4
            })
        );
    }

    #[test]
    fn a_silent_note_on_is_a_note_off() {
        assert_eq!(
            MidiMessage::parse(&[0x9F, 60, 0]),
            Some(MidiMessage::NoteOff {
                channel: 15,
                pitch: Note::C4
            })
        );
    }

    #[test]
    fn the_sustain_pedal_is_down_from_halfway() {
        let pedal = |value| MidiMessage::parse(&[0xB2, 64, value]);
        let down = |down| Some(MidiMessage::Sustain { channel: 2, down });
        assert_eq!(pedal(127), down(true));
        assert_eq!(pedal(64), down(true), "halfway");
        assert_eq!(pedal(63), down(false));
        assert_eq!(pedal(0), down(false));
    }

    #[test]
    fn other_messages_are_ignored() {
        assert_eq!(MidiMessage::parse(&[0xB0, 7, 100]), None, "volume knob");
        assert_eq!(
            MidiMessage::parse(&[0xB0, 66, 127]),
            None,
            "sostenuto pedal"
        );
        assert_eq!(MidiMessage::parse(&[0xE0, 0, 64]), None, "pitch bend");
        assert_eq!(MidiMessage::parse(&[0xF8]), None, "clock");
        assert_eq!(MidiMessage::parse(&[0x90, 60]), None, "too short");
        assert_eq!(MidiMessage::parse(&[0x90, 200, 1]), None, "not a data byte");
    }

    #[test]
    fn bytes_round_trip() {
        for message in [
            MidiMessage::NoteOn {
                channel: 9,
                pitch: Note::new(36),
                velocity: 127,
            },
            MidiMessage::NoteOff {
                channel: 2,
                pitch: Note::new(72),
            },
            MidiMessage::Sustain {
                channel: 5,
                down: true,
            },
            MidiMessage::Sustain {
                channel: 0,
                down: false,
            },
        ] {
            assert_eq!(MidiMessage::parse(&message.bytes()), Some(message));
        }
        let off = MidiMessage::NoteOff {
            channel: 0,
            pitch: Note::C4,
        };
        assert_eq!(*off.bytes(), [0x80, 60, 64]);
        let violin = MidiMessage::ProgramChange {
            channel: 3,
            program: 40,
        };
        assert_eq!(*violin.bytes(), [0xC3, 40]);
        assert_eq!(all_notes_off(15), [0xBF, 123, 0]);
    }
}
