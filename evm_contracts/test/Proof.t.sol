// SPDX-License-Identifier: UNLICENSED
pragma solidity ^0.8.13;

import {Test, console} from "forge-std/Test.sol";
import {CrossL2ProverV2} from "prover-contracts/core/prove_api/CrossL2ProverV2.sol";

contract ProofTest is Test {
    CrossL2ProverV2 public prover;

    function setUp() public {
        // prover = new CrossL2ProverV2("proof_api", 0x70997970C51812dc3A010C7d01b50e0d17dc79C8, bytes32(uint256(901)));
        prover =
            new CrossL2ProverV2("proof_api", vm.envAddress("SIGNER_ADDRESS"), bytes32(uint256(vm.envUint("CHAIN_ID"))));
    }

    function test_Proof() public view {
        bytes memory proof = vm.envBytes("PROOF");

        console.log("inspect polymer state");
        (bytes32 stateRoot, uint64 height, bytes memory signature) = prover.inspectPolymerState(proof);
        console.log("stateRoot", vm.toString(stateRoot));
        console.log("height", height);
        console.log("signature", vm.toString(signature));

        console.log("inspect log identifier");
        (uint32 srcChain, uint64 blockNumber, uint32 receiptIndex, uint32 logIndex) = prover.inspectLogIdentifier(proof);
        console.log("srcChain", srcChain);
        console.log("blockNumber", blockNumber);
        console.log("receiptIndex", receiptIndex);
        console.log("logIndex", logIndex);

        console.log("validate event");
        (uint32 chainId, address emittingContract, bytes memory topics, bytes memory unindexedData) =
            prover.validateEvent(proof);
        console.log("srcChainId", chainId);
        console.log("emittingContract", emittingContract);
        console.log("topics", vm.toString(topics));
        console.log("unindexedData", vm.toString(unindexedData));
    }

    function test_SvmProof() public view {
        bytes memory proof = vm.envBytes("PROOF");

        console.log("inspect polymer state");
        (bytes32 stateRoot, uint64 height, bytes memory signature) = prover.inspectPolymerState(proof);
        console.log("stateRoot", vm.toString(stateRoot));
        console.log("height", height);
        console.log("signature", vm.toString(signature));

        console.log("validate sol logs");
        (uint32 chainId, bytes32 programID, string[] memory logMessages) = prover.validateSolLogs(proof);
        console.log("chainId", chainId);
        console.log("programID", vm.toString(programID));
        console.log("logMessages.length", logMessages.length);
        for (uint256 i = 0; i < logMessages.length; i++) {
            console.log("logMessages[i]", logMessages[i]);
        }
    }
}
