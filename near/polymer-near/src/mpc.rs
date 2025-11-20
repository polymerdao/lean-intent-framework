use alloy::primitives::hex;
use near_sdk::near;
use schemars::JsonSchema;
use schemars::r#gen::SchemaGenerator;
use std::fmt::Display;

use crate::tx_proof::ContractError;

// Minimal types for MPC sign call

#[derive(Clone, Debug, Default)]
#[near(serializers=[json])]
pub struct SignRequestArgs {
    pub path: String,

    // Either one of the following two must be present.
    pub payload_v2: Option<Payload>,
    #[serde(rename = "payload")]
    pub deprecated_payload: Option<[u8; 32]>,

    // Either one of the following two must be present.
    pub domain_id: Option<DomainId>,
    #[serde(rename = "key_version")]
    pub deprecated_key_version: Option<u32>,
}

/// Each domain corresponds to a specific root key in a specific signature scheme. There may be
/// multiple domains per signature scheme. The domain ID uniquely identifies a domain.
#[near(serializers=[borsh, json])]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DomainId(pub u64);

impl Default for DomainId {
    fn default() -> Self {
        Self::legacy_ecdsa_id()
    }
}

impl DomainId {
    /// Returns the DomainId of the single ECDSA key present in the contract before V2.
    pub fn legacy_ecdsa_id() -> Self {
        Self(0)
    }
}

impl Display for DomainId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// A signature payload; the right payload must be passed in for the curve.
/// The json encoding for this payload converts the bytes to hex string.
#[derive(Debug, Clone, Eq, Ord, PartialEq, PartialOrd)]
#[near(serializers=[borsh, json])]
pub enum Payload {
    Ecdsa(
        #[borsh(schema(with_funcs(
            declaration = "<[u8; 32] as ::borsh::BorshSchema>::declaration",
            definitions = "<[u8; 32] as ::borsh::BorshSchema>::add_definitions_recursively"
        )))]
        Bytes<32, 32>,
    ),
    Eddsa(
        #[borsh(schema(with_funcs(
            declaration = "<Vec<u8> as ::borsh::BorshSchema>::declaration",
            definitions = "<Vec<u8> as ::borsh::BorshSchema>::add_definitions_recursively"
        )))]
        Bytes<32, 1232>,
    ),
}

impl Payload {
    pub fn from_legacy_ecdsa(bytes: [u8; 32]) -> Self {
        Payload::Ecdsa(Bytes::new(bytes.to_vec()).unwrap())
    }

    pub fn as_ecdsa(&self) -> Option<&[u8; 32]> {
        match self {
            Payload::Ecdsa(bytes) => Some(bytes.as_fixed_bytes()),
            _ => None,
        }
    }

    pub fn as_eddsa(&self) -> Option<&[u8]> {
        match self {
            Payload::Eddsa(bytes) => Some(bytes.as_bytes()),
            _ => None,
        }
    }
}

/// A byte array with a statically encoded minimum and maximum length.
/// The `new` function as well as json deserialization checks that the length is within bounds.
/// The borsh deserialization does not perform such checks, as the borsh serialization is only
/// used for internal contract storage.
#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
#[near(serializers=[borsh])]
pub struct Bytes<const MIN_LEN: usize, const MAX_LEN: usize>(Vec<u8>);

impl<const MIN_LEN: usize, const MAX_LEN: usize> Bytes<MIN_LEN, MAX_LEN> {
    pub fn new(bytes: Vec<u8>) -> Result<Self, ContractError> {
        if bytes.len() < MIN_LEN || bytes.len() > MAX_LEN {
            return Err(ContractError::InvalidPayload);
        }
        Ok(Self(bytes))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl<const N: usize> Bytes<N, N> {
    pub fn as_fixed_bytes(&self) -> &[u8; N] {
        self.0.as_slice().try_into().unwrap()
    }
}

impl<const MIN_LEN: usize, const MAX_LEN: usize> core::fmt::Debug for Bytes<MIN_LEN, MAX_LEN> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Bytes").field(&hex::encode(&self.0)).finish()
    }
}

impl<const MIN_LEN: usize, const MAX_LEN: usize> near_sdk::serde::Serialize
    for Bytes<MIN_LEN, MAX_LEN>
{
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: near_sdk::serde::Serializer,
    {
        hex::encode(&self.0).serialize(serializer)
    }
}

impl<'de, const MIN_LEN: usize, const MAX_LEN: usize> near_sdk::serde::Deserialize<'de>
    for Bytes<MIN_LEN, MAX_LEN>
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: near_sdk::serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        let bytes = hex::decode(&s).map_err(near_sdk::serde::de::Error::custom)?;
        Self::new(bytes).map_err(near_sdk::serde::de::Error::custom)
    }
}

impl<const MIN_LEN: usize, const MAX_LEN: usize> JsonSchema for Bytes<MIN_LEN, MAX_LEN> {
    fn schema_name() -> String {
        format!("Bytes_{}_{}", MIN_LEN, MAX_LEN)
    }

    fn json_schema(generator: &mut SchemaGenerator) -> schemars::schema::Schema {
        let mut schema = generator.subschema_for::<String>().into_object();
        schema.metadata().description = Some(format!(
            "Hex-encoded bytes with length between {} and {}",
            MIN_LEN, MAX_LEN
        ));
        schema.into()
    }
}
