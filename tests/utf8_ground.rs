use vte::{Params, Parser, Perform};

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Print(char),
    Execute(u8),
    Csi(Vec<Vec<u16>>, Vec<u8>, bool, char),
    Esc(Vec<u8>, bool, u8),
    Osc(Vec<Vec<u8>>, bool),
}

#[derive(Default)]
struct Capture {
    events: Vec<Event>,
    stop_after: Option<usize>,
}

impl Perform for Capture {
    fn print(&mut self, c: char) {
        self.events.push(Event::Print(c));
    }

    fn execute(&mut self, byte: u8) {
        self.events.push(Event::Execute(byte));
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], ignore: bool, action: char) {
        self.events.push(Event::Csi(
            params.iter().map(|param| param.to_vec()).collect(),
            intermediates.to_vec(),
            ignore,
            action,
        ));
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], ignore: bool, byte: u8) {
        self.events.push(Event::Esc(intermediates.to_vec(), ignore, byte));
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], bell_terminated: bool) {
        self.events
            .push(Event::Osc(params.iter().map(|param| param.to_vec()).collect(), bell_terminated));
    }

    fn terminated(&self) -> bool {
        self.stop_after.is_some_and(|limit| self.events.len() >= limit)
    }
}

#[test]
fn malformed_ground_preserves_print_and_execute_actions() {
    let input = b"a\xffb\x80\xc2\xa2\xf0\x28\x8c\xbc\x1b[31mZ";
    let mut parser = Parser::new();
    let mut capture = Capture::default();

    parser.advance(&mut capture, input);

    assert_eq!(capture.events, [
        Event::Print('a'),
        Event::Print('�'),
        Event::Print('b'),
        Event::Execute(0x80),
        Event::Print('¢'),
        Event::Print('�'),
        Event::Print('('),
        Event::Execute(0x8C),
        Event::Print('�'),
        Event::Csi(vec![vec![31]], vec![], false, 'm'),
        Event::Print('Z'),
    ],);
    assert!(parser.is_idle());
}

#[test]
fn malformed_ground_spans_restart_after_escape_sequences() {
    let input = b"\xff\x1b[31m\xfe\x1b(B\xfd\x1b]2;title\x07\xff";
    let mut parser = Parser::new();
    let mut capture = Capture::default();

    parser.advance(&mut capture, input);

    assert_eq!(capture.events, [
        Event::Print('�'),
        Event::Csi(vec![vec![31]], vec![], false, 'm'),
        Event::Print('�'),
        Event::Esc(vec![b'('], false, b'B'),
        Event::Print('�'),
        Event::Osc(vec![b"2".to_vec(), b"title".to_vec()], true),
        Event::Print('�'),
    ],);
}

#[test]
fn malformed_ground_preserves_partial_utf8_across_every_split() {
    let input = b"\xff\xc2\xa2\xf0\x9f\x8e\x89\xfe\xf0\x9f\x1b[31m\xf0";
    let expected = [
        Event::Print('�'),
        Event::Print('¢'),
        Event::Print('🎉'),
        Event::Print('�'),
        Event::Print('�'),
        Event::Csi(vec![vec![31]], vec![], false, 'm'),
        Event::Print('🦀'),
    ];

    for split in 0..=input.len() {
        let mut parser = Parser::new();
        let mut capture = Capture::default();
        parser.advance(&mut capture, &input[..split]);
        parser.advance(&mut capture, b"");
        parser.advance(&mut capture, &input[split..]);
        assert!(!parser.is_idle());
        parser.advance(&mut capture, b"\x9f\xa6\x80");
        assert_eq!(capture.events, expected, "split at {split}");
        assert!(parser.is_idle());
    }
}

#[test]
fn termination_after_invalid_utf8_preserves_consumed_offset() {
    let input = b"a\xffb\xff\x1b[31mZ";
    let mut parser = Parser::new();
    let mut capture = Capture { stop_after: Some(2), ..Capture::default() };

    let consumed = parser.advance_until_terminated(&mut capture, input);

    assert_eq!(consumed, 2);
    assert_eq!(capture.events, [Event::Print('a'), Event::Print('�')]);

    capture.stop_after = None;
    assert_eq!(
        parser.advance_until_terminated(&mut capture, &input[consumed..]),
        input.len() - consumed,
    );
    assert_eq!(capture.events, [
        Event::Print('a'),
        Event::Print('�'),
        Event::Print('b'),
        Event::Print('�'),
        Event::Csi(vec![vec![31]], vec![], false, 'm'),
        Event::Print('Z'),
    ],);
}

#[test]
fn termination_preserves_partial_utf8_and_escape_boundaries() {
    let mut parser = Parser::new();
    let mut capture = Capture::default();
    parser.advance(&mut capture, b"\xf0\x9f");
    capture.stop_after = Some(1);
    let input = b"\x8e\x89\xff\x1b[31mTAIL";

    let consumed = parser.advance_until_terminated(&mut capture, input);

    assert_eq!(consumed, 2);
    assert_eq!(capture.events, [Event::Print('🎉')]);
    capture.stop_after = Some(3);
    let next = parser.advance_until_terminated(&mut capture, &input[consumed..]);
    assert_eq!(next, 6);
    assert_eq!(capture.events, [
        Event::Print('🎉'),
        Event::Print('�'),
        Event::Csi(vec![vec![31]], vec![], false, 'm'),
    ],);
    assert_eq!(&input[consumed + next..], b"TAIL");
}

#[test]
fn advance_ignores_termination_during_malformed_ground() {
    let mut parser = Parser::new();
    let mut capture = Capture { stop_after: Some(1), ..Capture::default() };

    parser.advance(&mut capture, b"\xffa\xffb");

    assert_eq!(capture.events, [
        Event::Print('�'),
        Event::Print('a'),
        Event::Print('�'),
        Event::Print('b')
    ],);
}
