//! The calendar conformance suite on the Google Calendar adapter and [`FakeGoogle`].
use kbox_conformance::google_calendar::FakeGoogle;

kbox_conformance::calendar_suite!(FakeGoogle::start);
