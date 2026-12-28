//! Public-address HTTP guard re-exported from [`kbox_net::public_http`].

#[allow(unused_imports)]
pub use kbox_net::public_http::{
    NotPublic, PublicResolver, allowed_hop, image_url, is_public, read_bounded, vetted,
};
