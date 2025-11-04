// SPDX-License-Identifier: UNLICENSED
pragma solidity ^0.8.13;

import {Script, console} from "forge-std/Script.sol";
import {CrossL2ProverV2} from "prover-contracts/core/prove_api/CrossL2ProverV2.sol";
import {ERC20Mock} from "@openzeppelin/contracts/mocks/token/ERC20Mock.sol";

/**
 * @title Deploy
 * @notice Deploy contracts for testing
 */
contract Deploy is Script {
    uint256 deployer = vm.envUint("PolymerDeployerPK");
    uint256 sequencerPK = vm.envUint("SequencerPK");
    address sequencerAddr = vm.addr(sequencerPK);
    uint256 polymerEscrowPK = vm.envUint("PolymerEscrowPK");
    uint256 swapperPK = vm.envUint("SwapperPK");
    uint256 solverPK = vm.envUint("SolverPK");

    uint256 peptideChainId = 901;

    // Contracts to be deployed in order
    CrossL2ProverV2 public prover;
    ERC20Mock public erc20Token;

    function run() public {
        console.log("Deploying contracts...");

        // use the same deployer for all contracts for testing only!
        vm.startBroadcast(deployer);
        prover = new CrossL2ProverV2("proof_api", sequencerAddr, bytes32(peptideChainId));
        erc20Token = new ERC20Mock();

        // setup for e2e tests
        erc20Token.mint(vm.addr(deployer), 1000 ether);
        erc20Token.mint(vm.addr(sequencerPK), 1000 ether);

        // generate events for testing
        erc20Token.approve(vm.addr(deployer), 100 ether);
        for (uint256 i = 1; i <= 100; i++) {
            erc20Token.transfer(vm.addr(i), i * 100);
        }
        vm.stopBroadcast();

        vm.startBroadcast(swapperPK);
        address escrowAddr = vm.addr(polymerEscrowPK);
        for (uint256 i = 1; i <= 100; i++) {
            bytes memory hash = abi.encodePacked(bytes32(i));
            (bool _ok,) = escrowAddr.call{value: i * 0.001 ether}(hash);
        }
        vm.stopBroadcast();

        // Save deployed addresses to JSON file
        saveDeployedAddresses();
    }

    function saveDeployedAddresses() internal {
        string memory path = "testdata/deployments.json";

        vm.serializeAddress("", "ProverAddr", address(prover));
        vm.serializeAddress("", "SequencerAddr", vm.addr(sequencerPK));
        vm.serializeAddress("", "EscrowAddr", vm.addr(polymerEscrowPK));
        vm.serializeAddress("", "SwapperAddr", vm.addr(swapperPK));
        vm.serializeAddress("", "SolverAddr", vm.addr(solverPK));
        vm.writeJson(vm.serializeAddress("", "ERC20Token", address(erc20Token)), path);

        console.log("Deployed addresses saved to", path);
    }
}
