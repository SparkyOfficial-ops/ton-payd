use tonpay_domain::{NanoAmount, TonAddress};
use tonpay_payin::DepositAddressDeriver;

#[test]
fn unique_subwallet_deposit_addresses_are_deterministic_and_sweepable() {
    let pubkey = [0x7bu8; 32];
    let deriver = DepositAddressDeriver::new(pubkey, 0);

    let d1 = deriver.derive(1001).unwrap();
    let d1_again = deriver.derive(1001).unwrap();
    let d2 = deriver.derive(1002).unwrap();

    assert_eq!(d1.address, d1_again.address);
    assert_ne!(d1.address, d2.address);

    let treasury = TonAddress::new(0, [0xfe; 32]);
    // Too small to sweep
    assert!(deriver
        .plan_sweep(
            &d1,
            treasury,
            NanoAmount::new(30_000_000),
            NanoAmount::new(20_000_000),
            NanoAmount::new(50_000_000),
        )
        .is_none());

    // Large enough to sweep
    let plan = deriver
        .plan_sweep(
            &d1,
            treasury,
            NanoAmount::new(5_000_000_000),
            NanoAmount::new(20_000_000),
            NanoAmount::new(50_000_000),
        )
        .unwrap();
    assert_eq!(plan.sweep_amount, NanoAmount::new(4_980_000_000));
    assert_eq!(plan.to_treasury_address, treasury);
}
